//! What `mergus preview` prints: the columns of a step, its row count and the rows asked for
//! (MG-REQ-0680.1), as text for a person and as data (MG-REQ-0680.4).

use std::fmt::Write as _;

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Preview, PreviewCell, PreviewColumn, UsedParameter,
};
use mergus_cycle::PreviewedStep;

use crate::error::CliError;
use crate::output::{Output, no_result};

/// Reports `shown`, a step of `model`, whose first row shown is the one after `offset`.
///
/// # Errors
///
/// Fails when standard output cannot be written.
pub(crate) fn report(
    output: &mut Output<'_>,
    model: &str,
    offset: u64,
    shown: &PreviewedStep,
) -> Result<(), CliError> {
    output.report(&text(model, offset, shown))?;
    let page = &shown.page;
    let columns = page.columns.iter().map(|column| PreviewColumn {
        name: column.name.clone(),
        r#type: column.data_type.clone(),
    });
    let cells = |row: &Vec<Option<String>>| {
        let cells = row.iter().cloned();
        cells.map(|text| PreviewCell { text }).collect()
    };
    output.set_result(CommandResult {
        preview: Some(Preview {
            model: model.to_owned(),
            step: shown.step.clone(),
            columns: columns.collect(),
            row_count: i64::try_from(page.row_count).unwrap_or(i64::MAX),
            offset: i64::try_from(offset).unwrap_or(i64::MAX),
            untrusted_rows: page.rows.iter().map(cells).collect(),
            parameters: shown.parameters.clone(),
        }),
        ..no_result()
    });
    Ok(())
}

/// `shown` for a person: the step, its columns with their types, and one line per row.
fn text(model: &str, offset: u64, shown: &PreviewedStep) -> String {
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
    let mut text = heading(model, shown);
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

/// The first lines of `shown`: the step, and each parameter it was computed with.
fn heading(model: &str, shown: &PreviewedStep) -> String {
    let mut text = format!(
        "model `{model}`, step `{}`: {} row(s)\n",
        shown.step, shown.page.row_count
    );
    for UsedParameter {
        name,
        value,
        origin,
    } in &shown.parameters
    {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "`{name}` = {} ({origin})", printed(value));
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
    use mergus_contracts::generated::mergus_events_v1::UsedParameter;
    use mergus_cycle::{Page, PreviewedStep};
    use mergus_ports::ResultColumn;

    use super::text;

    #[test]
    fn mg_req_0680_1_a_person_reads_the_columns_their_types_and_the_rows() {
        let column = |name: &str, data_type: &str| ResultColumn {
            name: name.to_owned(),
            data_type: data_type.to_owned(),
        };
        let shown = PreviewedStep {
            warnings: Vec::new(),
            step: "base".to_owned(),
            page: Page {
                columns: vec![column("id", "BIGINT"), column("name", "VARCHAR")],
                rows: vec![
                    vec![Some("10".to_owned()), Some("a\u{1b}[2J\nb".to_owned())],
                    vec![Some("11".to_owned()), None],
                ],
                row_count: 40,
            },
            parameters: vec![UsedParameter {
                name: "min".to_owned(),
                value: "5".to_owned(),
                origin: "--param".to_owned(),
            }],
        };
        assert_eq!(
            text("orders", 10, &shown),
            "model `orders`, step `base`: 40 row(s)\n\
             `min` = 5 (--param)\n\
             id     | name\n\
             BIGINT | VARCHAR\n\
             10     | a\\u{1b}[2J\\nb\n\
             11     | NULL\n\
             rows 11 to 12\n"
        );
    }
}
