//! The checks of the `pii` member of a manifest table (MG-REQ-1037.1): a non-empty array of
//! columns sorted by name, no column twice, each with a non-empty array of labels, sorted,
//! each once.

use serde_json::Value;

use crate::Violation;

/// Pushes to `out` a violation for each rule of MG-REQ-1037.1 that the `pii` member of
/// `table`, at `at`, breaks; nothing when it is absent.
pub(crate) fn check_pii(table: &Value, at: &str, out: &mut Vec<Violation>) {
    let Some(columns) = table.get("pii").and_then(Value::as_array) else {
        return;
    };
    let at = format!("{at}/pii");
    if columns.is_empty() {
        out.push(violation(&at, "`pii` is absent, never empty"));
    }
    let names: Vec<&str> = columns
        .iter()
        .map(|column| column["column"].as_str().unwrap_or_default())
        .collect();
    if !strictly_sorted(&names) {
        out.push(violation(&at, "the columns are sorted by name, each once"));
    }
    for (index, column) in columns.iter().enumerate() {
        let labels: Vec<&str> = column["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|label| label.as_str().unwrap_or_default())
            .collect();
        if labels.is_empty() || !strictly_sorted(&labels) {
            out.push(violation(
                &format!("{at}/{index}/labels"),
                "the labels are a non-empty array, sorted, each once",
            ));
        }
    }
}

/// Whether `items` is sorted with no item twice.
fn strictly_sorted(items: &[&str]) -> bool {
    items.windows(2).all(|pair| pair[0] < pair[1])
}

fn violation(pointer: &str, message: &str) -> Violation {
    Violation {
        pointer: pointer.to_owned(),
        message: message.to_owned(),
    }
}
