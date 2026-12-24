//! The lines of `status` (MG-REQ-1121.5).

use serde_json::Value;

/// What separates the columns of a line.
const GAP: &str = "  ";

/// The human output of `document`: one line per table, its name padded to the longest,
/// its state and, when it has any, its reasons joined by `; ` (MG-REQ-1121.5).
pub(super) fn lines(document: &Value) -> String {
    let tables = document["tables"].as_array().cloned().unwrap_or_default();
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let width = tables
        .iter()
        .map(|table| text(&table["name"]).chars().count())
        .max()
        .unwrap_or_default();
    let mut lines = String::new();
    for table in &tables {
        let name = text(&table["name"]);
        let reasons: Vec<String> = table["reasons"]
            .as_array()
            .map(|reasons| reasons.iter().map(text).collect())
            .unwrap_or_default();
        let mut line = format!("{name:<width$}{GAP}{}", text(&table["state"]));
        if !reasons.is_empty() {
            line.push_str(GAP);
            line.push_str(&reasons.join("; "));
        }
        lines.push_str(&line);
        lines.push('\n');
    }
    lines
}
