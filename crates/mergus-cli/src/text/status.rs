//! The lines of `status` (MG-REQ-1121.5).

use mergus_contracts::{Text, Value as Variable, text};
use serde_json::Value;

use super::{recorded, row};

/// What separates the columns of a line.
const GAP: &str = "  ";

/// The human output of `document`: one line per table, its name padded to the longest,
/// its state and, when it has any, its reasons joined by `; ` (MG-REQ-1121.5).
pub(super) fn lines(document: &Value) -> Vec<Text> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let tables = || document["tables"].as_array().into_iter().flatten();
    let width = tables()
        .map(|table| text(&table["name"]).chars().count())
        .max()
        .unwrap_or_default();
    tables()
        .map(|table| {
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
            row(line, GAP)
        })
        .collect()
}
