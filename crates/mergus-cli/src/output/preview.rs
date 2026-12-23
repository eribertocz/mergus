//! What `mergus preview` prints: the columns of a step, its row count and the rows asked for
//! (MG-REQ-0680.1), as text for a person and as data (MG-REQ-0680.4).

use std::fmt::Write as _;

use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Preview, PreviewCell, PreviewColumn, UsedParameter,
};
use mergus_ops::{day, rfc3339};
use mergus_ports::Timestamp;
use mergus_project::RunParameters;
use mergus_runtime::Page;

use super::{Output, no_result};
use crate::error::CliError;

/// The origin of the run parameters, which Mergus sets.
const MERGUS: &str = "mergus";

/// A step and the rows of it to show.
pub(crate) struct Shown {
    /// The step.
    pub(crate) step: String,
    /// Its rows.
    pub(crate) page: Page,
    /// The run parameters it was computed with.
    pub(crate) parameters: Vec<String>,
    /// Their values.
    pub(crate) values: RunParameters,
}

impl Output<'_> {
    /// Reports `shown`, a step of `model`, whose first row shown is the one after `offset`.
    ///
    /// # Errors
    ///
    /// Fails when standard output cannot be written.
    pub(crate) fn preview(
        &mut self,
        model: &str,
        offset: u64,
        shown: &Shown,
    ) -> Result<(), CliError> {
        self.report(&text(model, offset, shown))?;
        let page = &shown.page;
        let columns = page.columns.iter().map(|column| PreviewColumn {
            name: column.name.clone(),
            r#type: column.data_type.clone(),
        });
        let cells = |row: &Vec<Option<String>>| {
            let cells = row.iter().cloned();
            cells.map(|text| PreviewCell { text }).collect()
        };
        let parameters = shown.parameters.iter().map(|name| UsedParameter {
            name: name.clone(),
            value: parameter_value(&shown.values, name),
            origin: MERGUS.to_owned(),
        });
        self.set_result(CommandResult {
            preview: Some(Preview {
                model: model.to_owned(),
                step: shown.step.clone(),
                columns: columns.collect(),
                row_count: i64::try_from(page.row_count).unwrap_or(i64::MAX),
                offset: i64::try_from(offset).unwrap_or(i64::MAX),
                untrusted_rows: page.rows.iter().map(cells).collect(),
                parameters: parameters.collect(),
            }),
            ..no_result()
        });
        Ok(())
    }
}

/// The value of the run parameter `name` in `values`, as canonical JSON.
pub(crate) fn parameter_value(values: &RunParameters, name: &str) -> String {
    let instant = |micros: i64| rfc3339(Timestamp::from_unix_nanos(i128::from(micros) * 1_000));
    let text = match name {
        "run_date" => day(Timestamp::from_unix_nanos(
            i128::from(values.run_date) * 86_400_000_000_000,
        )),
        "period_start" => instant(values.period_start),
        "period_end" => instant(values.period_end),
        _ => return canonical_json(&serde_json::Value::Null),
    };
    canonical_json(&serde_json::Value::String(text))
}

/// `shown` for a person: the step, its columns with their types, and one line per row.
fn text(model: &str, offset: u64, shown: &Shown) -> String {
    let page = &shown.page;
    let mut lines: Vec<Vec<String>> = vec![
        page.columns.iter().map(|it| printed(&it.name)).collect(),
        page.columns
            .iter()
            .map(|it| printed(&it.data_type))
            .collect(),
    ];
    for row in &page.rows {
        let cells = row
            .iter()
            .map(|cell| cell.as_deref().map_or("NULL".to_owned(), printed));
        lines.push(cells.collect());
    }
    let widths: Vec<usize> = (0..page.columns.len())
        .map(|at| {
            let cells = lines.iter().filter_map(|line| line.get(at));
            cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
        })
        .collect();
    let mut text = format!(
        "model `{model}`, step `{}`: {} row(s)\n",
        shown.step, page.row_count
    );
    for line in lines {
        let cells: Vec<String> = line
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        text.push_str(cells.join(" | ").trim_end());
        text.push('\n');
    }
    let rows = u64::try_from(page.rows.len()).unwrap_or(u64::MAX);
    if rows < page.row_count {
        let (first, last) = (offset.saturating_add(1), offset.saturating_add(rows));
        // Writing to a `String` cannot fail.
        let _ = match rows {
            0 => writeln!(text, "no row shown after {offset}"),
            _ => writeln!(text, "rows {first} to {last}"),
        };
    }
    text
}

/// `text` on one line, its control characters escaped: it comes from the sources, and could
/// drive the terminal.
fn printed(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            line.extend(character.escape_default());
        } else {
            line.push(character);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use mergus_ports::ResultColumn;
    use mergus_project::RunParameters;
    use mergus_runtime::Page;

    use super::{Shown, parameter_value, text};

    #[test]
    fn mg_req_0680_1_a_person_reads_the_columns_their_types_and_the_rows() {
        let column = |name: &str, data_type: &str| ResultColumn {
            name: name.to_owned(),
            data_type: data_type.to_owned(),
        };
        let shown = Shown {
            step: "base".to_owned(),
            page: Page {
                columns: vec![column("id", "BIGINT"), column("name", "VARCHAR")],
                rows: vec![
                    vec![Some("10".to_owned()), Some("a\u{1b}[2J\nb".to_owned())],
                    vec![Some("11".to_owned()), None],
                ],
                row_count: 40,
            },
            parameters: Vec::new(),
            values: RunParameters::default(),
        };
        assert_eq!(
            text("orders", 10, &shown),
            "model `orders`, step `base`: 40 row(s)\n\
             id     | name\n\
             BIGINT | VARCHAR\n\
             10     | a\\u{1b}[2J\\nb\n\
             11     | NULL\n\
             rows 11 to 12\n"
        );
    }

    #[test]
    fn mg_req_0680_1_a_person_reads_which_rows_are_shown() {
        let shown = |rows: usize, row_count| Shown {
            step: "base".to_owned(),
            page: Page {
                columns: vec![ResultColumn {
                    name: "id".to_owned(),
                    data_type: "BIGINT".to_owned(),
                }],
                rows: vec![vec![Some("1".to_owned())]; rows],
                row_count,
            },
            parameters: Vec::new(),
            values: RunParameters::default(),
        };
        let last = |offset, shown: &Shown| {
            let text = text("orders", offset, shown);
            text.lines().last().unwrap().to_owned()
        };
        assert_eq!(last(0, &shown(2, 2)), "1");
        assert_eq!(last(0, &shown(2, 3)), "rows 1 to 2");
        assert_eq!(last(9, &shown(0, 3)), "no row shown after 9");
    }

    #[test]
    fn mg_req_0680_4_parameters_are_canonical_json() {
        let values = RunParameters {
            run_date: 20_809,
            period_start: 1_797_903_000_500_000,
            period_end: 1_797_906_600_000_000,
        };
        assert_eq!(parameter_value(&values, "run_date"), "\"2026-12-22\"");
        assert_eq!(
            parameter_value(&values, "period_start"),
            "\"2026-12-22T01:30:00.500Z\""
        );
        assert_eq!(
            parameter_value(&values, "period_end"),
            "\"2026-12-22T02:30:00.000Z\""
        );
        assert_eq!(parameter_value(&values, "unknown"), "null");
    }
}
