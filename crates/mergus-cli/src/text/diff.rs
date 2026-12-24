//! The six sections of `diff` (MG-REQ-1221.1).

use serde_json::Value;

/// What separates the columns of a line.
const GAP: &str = "  ";

/// What stands for a value a side does not have.
const NONE: &str = "-";

/// The human output of `document`: the six sections in order, Models, Schema, Schema gate,
/// Rows, Tests and Cost, each a title and its lines indented, `none` when it has none
/// (MG-REQ-1221.1).
pub(super) fn lines(document: &Value) -> String {
    let value = document;
    let gate = &value["schema_gate"];
    let cost = &value["cost"];
    let verdict = if gate["differs"].as_bool() == Some(true) {
        "the model hashes differ"
    } else {
        "the model hashes are equal"
    };
    let sections = [
        ("Models", each(value, "models", &["name", "class"])),
        (
            "Schema",
            items(value, "schema").iter().map(column_change).collect(),
        ),
        (
            "Schema gate",
            vec![
                format!("from{GAP}{}", text(&gate["from_model_hash"])),
                format!("to{GAP}{}", text(&gate["to_model_hash"])),
                verdict.to_owned(),
            ],
        ),
        (
            "Rows",
            items(value, "rows").iter().map(table_rows).collect(),
        ),
        ("Tests", items(value, "tests").iter().map(test).collect()),
        (
            "Cost",
            vec![format!(
                "shared {}, others {}, recomputing the others took {} ms",
                cost["shared"], cost["others"], cost["duration_ms"]
            )],
        ),
    ];
    sections
        .into_iter()
        .map(|(title, lines)| section(title, lines))
        .collect()
}

/// A section of the human output: its title, then each line indented, `none` when it has
/// none.
fn section(title: &str, lines: Vec<String>) -> String {
    let mut out = format!("{title}\n");
    if lines.is_empty() {
        out.push_str(GAP);
        out.push_str("none\n");
    }
    for line in lines {
        out.push_str(GAP);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// The items of the array `member` of `value`.
fn items<'a>(value: &'a Value, member: &str) -> &'a [Value] {
    value[member].as_array().map_or(&[], Vec::as_slice)
}

/// One line per item of the array `member` of `value`: its `fields`, separated by [`GAP`].
fn each(value: &Value, member: &str, fields: &[&str]) -> Vec<String> {
    items(value, member)
        .iter()
        .map(|item| {
            fields
                .iter()
                .map(|field| text(&item[*field]))
                .collect::<Vec<_>>()
                .join(GAP)
        })
        .collect()
}

/// `value` as text, [`NONE`] when it is missing.
fn text(value: &Value) -> String {
    match value {
        Value::Null => NONE.to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A column side: its logical type, then `nullable` when it is; [`NONE`] when missing.
fn column(side: &Value) -> String {
    if side.is_null() {
        return NONE.to_owned();
    }
    let mut column = text(&side["logical_type"]);
    if side["nullable"].as_bool() == Some(true) {
        column.push_str(" nullable");
    }
    column
}

/// A line of the schema section: table, column, change, then each side.
fn column_change(change: &Value) -> String {
    [
        text(&change["table"]),
        text(&change["column"]),
        text(&change["change"]),
        format!("{} -> {}", column(&change["from"]), column(&change["to"])),
    ]
    .join(GAP)
}

/// A side of the rows section: its row count and sums, [`NONE`] when missing.
fn rows(side: &Value) -> String {
    if side.is_null() {
        return NONE.to_owned();
    }
    let mut parts = vec![format!("{} rows", text(&side["row_count"]))];
    parts.extend(
        items(side, "sums")
            .iter()
            .map(|sum| format!("sum({}) {}", text(&sum["column"]), text(&sum["sum"]))),
    );
    parts.join(", ")
}

/// A line of the rows section: the table, then each side.
fn table_rows(table: &Value) -> String {
    [
        text(&table["table"]),
        format!("{} -> {}", rows(&table["from"]), rows(&table["to"])),
    ]
    .join(GAP)
}

/// A line of the tests section: model, test, then its status on each side.
pub(super) fn test(test: &Value) -> String {
    [
        text(&test["model"]),
        text(&test["test"]),
        format!(
            "{} -> {}",
            text(&test["from_status"]),
            text(&test["to_status"])
        ),
    ]
    .join(GAP)
}
