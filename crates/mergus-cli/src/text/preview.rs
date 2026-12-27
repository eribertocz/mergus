//! What `preview` shows for a person: the columns of a step, its row count and the rows asked for
//! (MG-REQ-0680.1).

use mergus_contracts::generated::mergus_events_v1::{Preview, UsedParameter};
use mergus_contracts::{Text, text};

/// `shown` for a person: the step, its columns with their types, and one line per row.
pub(super) fn lines(shown: &Preview) -> Vec<Text> {
    let mut table: Vec<Vec<String>> = vec![
        shown.columns.iter().map(|it| printed(&it.name)).collect(),
        shown.columns.iter().map(|it| printed(&it.r#type)).collect(),
    ];
    for row in &shown.untrusted_rows {
        let cells = row
            .iter()
            .map(|cell| cell.text.as_deref().map_or("NULL".to_owned(), printed));
        table.push(cells.collect());
    }
    let widths: Vec<usize> = (0..shown.columns.len())
        .map(|at| {
            let cells = table.iter().filter_map(|line| line.get(at));
            cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
        })
        .collect();
    let mut lines = heading(shown);
    for line in table {
        let cells: Vec<String> = line
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        lines.push(Text::verbatim(cells.join(" | ").trim_end()));
    }
    let rows = i64::try_from(shown.untrusted_rows.len()).unwrap_or(i64::MAX);
    if rows < shown.row_count {
        let offset = shown.offset;
        let (first, last) = (offset.saturating_add(1), offset.saturating_add(rows));
        let (first, last) = (first.to_string(), last.to_string());
        lines.push(match rows {
            0 => text!("cli-preview-no-row", offset = offset.to_string()),
            _ => text!("cli-preview-rows", first, last),
        });
    }
    lines
}

/// The first lines of `shown`: the step, and each parameter it was computed with.
fn heading(shown: &Preview) -> Vec<Text> {
    let step = text!(
        "cli-preview",
        model = &shown.model,
        step = &shown.step,
        rows = shown.row_count.to_string()
    );
    let parameters = shown.parameters.iter().map(|used| {
        let UsedParameter {
            name,
            value,
            origin,
        } = used;
        Text::verbatim(format!("`{name}` = {} ({origin})", printed(value)))
    });
    std::iter::once(step).chain(parameters).collect()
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
    use mergus_contracts::generated::mergus_events_v1::{
        Preview, PreviewCell, PreviewColumn, UsedParameter,
    };

    use mergus_contracts::Language;

    /// What a person reads of `shown`.
    fn lines(shown: &Preview) -> String {
        crate::text::shown(&super::lines(shown), Language::English)
    }

    #[test]
    fn mg_req_0680_1_a_person_reads_the_columns_their_types_and_the_rows() {
        let column = |name: &str, data_type: &str| PreviewColumn {
            name: name.to_owned(),
            r#type: data_type.to_owned(),
        };
        let row = |cells: [Option<&str>; 2]| {
            let cells = cells.map(|text| PreviewCell {
                text: text.map(str::to_owned),
            });
            cells.to_vec()
        };
        let shown = Preview {
            model: "orders".to_owned(),
            step: "base".to_owned(),
            columns: vec![column("id", "BIGINT"), column("name", "VARCHAR")],
            row_count: 40,
            offset: 10,
            untrusted_rows: vec![
                row([Some("10"), Some("a\u{1b}[2J\nb")]),
                row([Some("11"), None]),
            ],
            parameters: vec![UsedParameter {
                name: "min".to_owned(),
                value: "5".to_owned(),
                origin: "--param".to_owned(),
            }],
        };
        assert_eq!(
            lines(&shown),
            "model `orders`, step `base`: 40 row(s)\n\
             `min` = 5 (--param)\n\
             id     | name\n\
             BIGINT | VARCHAR\n\
             10     | a\\u{1b}[2J\\nb\n\
             11     | NULL\n\
             rows 11 to 12\n"
        );
    }
    #[test]
    fn mg_req_0680_1_a_person_reads_which_rows_are_shown() {
        let last = |offset, rows: usize, row_count| {
            let shown = Preview {
                model: "orders".to_owned(),
                step: "base".to_owned(),
                columns: vec![PreviewColumn {
                    name: "id".to_owned(),
                    r#type: "BIGINT".to_owned(),
                }],
                row_count,
                offset,
                untrusted_rows: vec![
                    vec![PreviewCell {
                        text: Some("1".to_owned()),
                    }];
                    rows
                ],
                parameters: Vec::new(),
            };
            lines(&shown).lines().last().unwrap().to_owned()
        };
        assert_eq!(last(0, 2, 2), "1");
        assert_eq!(last(0, 2, 3), "rows 1 to 2");
        assert_eq!(last(9, 0, 3), "no row shown after 9");
    }
}
