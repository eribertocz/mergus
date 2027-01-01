//! The lines of `status` (MG-REQ-1121.5).

use mergus_contracts::time::parse_rfc3339;
use mergus_contracts::{Text, Value as Variable, text};
use serde_json::Value;

use super::{recorded, row};

/// What separates the columns of a line.
const GAP: &str = "  ";

/// The nanoseconds of a day.
const DAY: i128 = 86_400_000_000_000;

/// The human output of `document`: one line per table, its name padded to the longest,
/// its state and, when it has any, its reasons joined by `; ` (MG-REQ-1121.5) and its older inputs
/// (MG-REQ-0755.3); then the tables that raw lacks to be complete (MG-REQ-0754.3).
pub(super) fn lines(document: &Value) -> Vec<Text> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let tables = || document["tables"].as_array().into_iter().flatten();
    let width = tables()
        .map(|table| text(&table["name"]).chars().count())
        .max()
        .unwrap_or_default();
    let states = tables().map(|table| {
        let name = text(&table["name"]);
        let mut line = vec![
            Text::verbatim(format!("{name:<width$}")),
            text!("cli-health", state = text(&table["state"])),
        ];
        let reasons = table["reasons"].as_array().into_iter().flatten();
        let reasons: Vec<Text> = reasons.map(|reason| recorded(&text(reason))).collect();
        if !reasons.is_empty() {
            line.push(text!("cli-row", parts = Variable::Listed(reasons, "; ")));
        }
        line.extend(older(table));
        line.extend(trust(table));
        row(line, GAP)
    });
    states.chain(missing(document)).collect()
}

/// What the document of a table says of its lineage when it is not complete (MG-REQ-1129.5).
pub(super) fn trust(table: &Value) -> Option<Text> {
    let state = table["lineage"].as_str()?;
    let cause = recorded(table["lineage_cause"].as_str()?);
    Some(lineage(state, cause))
}

/// That the lineage of a table is `state`, `partial` or `none`, because of `cause`.
pub(super) fn lineage(state: &str, cause: Text) -> Text {
    match state {
        "none" => text!("cli-lineage-none", cause),
        _ => text!("cli-lineage-partial", cause),
    }
}

/// What the document of a table says of its inputs whose rows are of an earlier load than the
/// others (MG-REQ-0755.3).
pub(super) fn older(table: &Value) -> impl Iterator<Item = Text> {
    let older = table["older_inputs"].as_array().into_iter().flatten();
    older.map(|input| {
        let table = input["table"].as_str().unwrap_or_default();
        text!("cli-older", table, date = day(&input["loaded_at"]))
    })
}

/// The lines of the tables that raw lacks to be complete in `document`, and of the last raw that
/// was (MG-REQ-0754.3).
fn missing(document: &Value) -> Vec<Text> {
    let at = |value: &Value| value.as_str().and_then(parse_rfc3339);
    let tables = document["missing_tables"].as_array().into_iter().flatten();
    let mut lines: Vec<Text> = tables
        .map(|missing| {
            let since = at(&missing["failing_since"]).zip(at(&document["checked_at"]));
            let days = since.map_or(0, |(since, now)| (now - since) / DAY);
            let days = u64::try_from(days).unwrap_or_default();
            let table = missing["table"].as_str().unwrap_or_default();
            match missing["code"].as_str() {
                Some(code) => text!("cli-missing-code", table, code, days),
                None => text!("cli-missing", table, days),
            }
        })
        .collect();
    if !lines.is_empty() && document["raw_completed_at"].is_string() {
        lines.push(text!(
            "cli-raw-of",
            date = day(&document["raw_completed_at"])
        ));
    }
    lines
}

/// The day of the time `at`.
fn day(at: &Value) -> &str {
    at.as_str().and_then(|at| at.get(..10)).unwrap_or_default()
}
