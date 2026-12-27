//! The six sections of `diff` (MG-REQ-1221.1).

use mergus_contracts::{Text, text};
use serde_json::Value;

use super::row;

/// What separates the columns of a line.
const GAP: &str = "  ";

/// What stands for a value a side does not have.
const NONE: &str = "-";

/// The human output of `document`: the six sections in order, Models, Schema, Schema gate,
/// Rows, Tests and Cost, each a title and its lines indented, `none` when it has none
/// (MG-REQ-1221.1).
pub(super) fn lines(document: &Value) -> Vec<Text> {
    let value = document;
    let gate = &value["schema_gate"];
    let cost = &value["cost"];
    let verdict = if gate["differs"].as_bool() == Some(true) {
        "cli-diff-hashes-differ"
    } else {
        "cli-diff-hashes-equal"
    };
    let of = |member: &str, line: fn(&Value) -> Text| items(value, member).iter().map(line);
    let sections = [
        ("cli-diff-models", of("models", model).collect()),
        ("cli-diff-schema", of("schema", column_change).collect()),
        (
            "cli-diff-schema-gate",
            vec![
                text!("cli-diff-from", hash = text(&gate["from_model_hash"])),
                text!("cli-diff-to", hash = text(&gate["to_model_hash"])),
                Text::new(verdict),
            ],
        ),
        ("cli-diff-rows", of("rows", table_rows).collect()),
        ("cli-diff-tests", of("tests", test).collect()),
        (
            "cli-diff-cost",
            vec![text!(
                "cli-diff-shared",
                shared = cost["shared"].to_string(),
                others = cost["others"].to_string(),
                duration = cost["duration_ms"].to_string()
            )],
        ),
    ];
    sections
        .into_iter()
        .flat_map(|(title, lines)| section(Text::new(title), lines))
        .collect()
}

/// A section of the human output: its title, then each line indented, `none` when it has
/// none.
fn section(title: Text, mut lines: Vec<Text>) -> Vec<Text> {
    if lines.is_empty() {
        lines.push(text!("cli-none"));
    }
    let indented = lines
        .into_iter()
        .map(|line| row(vec![Text::verbatim(""), line], GAP));
    std::iter::once(title).chain(indented).collect()
}

/// The items of the array `member` of `value`.
fn items<'a>(value: &'a Value, member: &str) -> &'a [Value] {
    value[member].as_array().map_or(&[], Vec::as_slice)
}

/// A line of the models section: the model and its class.
fn model(model: &Value) -> Text {
    Text::verbatim([text(&model["name"]), text(&model["class"])].join(GAP))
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
fn column_change(change: &Value) -> Text {
    Text::verbatim(
        [
            text(&change["table"]),
            text(&change["column"]),
            text(&change["change"]),
            format!("{} -> {}", column(&change["from"]), column(&change["to"])),
        ]
        .join(GAP),
    )
}

/// A side of the rows section: its row count and sums, [`NONE`] when missing.
fn rows(side: &Value) -> Text {
    if side.is_null() {
        return Text::verbatim(NONE);
    }
    let count = text!("cli-diff-row-count", count = text(&side["row_count"]));
    let sums = items(side, "sums").iter().map(|sum| {
        Text::verbatim(format!(
            "sum({}) {}",
            text(&sum["column"]),
            text(&sum["sum"])
        ))
    });
    row(std::iter::once(count).chain(sums).collect(), ", ")
}

/// A line of the rows section: the table, then each side.
fn table_rows(table: &Value) -> Text {
    let sides = row(vec![rows(&table["from"]), rows(&table["to"])], " -> ");
    row(vec![Text::verbatim(text(&table["table"])), sides], GAP)
}

/// A line of the tests section: model, test, then its status on each side.
pub(super) fn test(test: &Value) -> Text {
    Text::verbatim(
        [
            text(&test["model"]),
            text(&test["test"]),
            format!(
                "{} -> {}",
                text(&test["from_status"]),
                text(&test["to_status"])
            ),
        ]
        .join(GAP),
    )
}
