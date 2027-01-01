//! The parts of a query whose rows come from no table (MG-REQ-1129.2).

use serde_json::{Map, Value};

use super::member;

/// Whether `node` gives rows that come from no table: a list of values, a function that is given
/// no column and no query, or a `SELECT` without `FROM` that names no column.
pub(super) fn is_made(node: &Map<String, Value>) -> bool {
    match member(node, "type") {
        "EXPRESSION_LIST" | "TABLE_FUNCTION" => !node.values().any(reads),
        "SELECT_NODE" => {
            let from = node.get("from_table").and_then(Value::as_object);
            from.is_some_and(|from| member(from, "type") == "EMPTY") && !node.values().any(reads)
        }
        _ => false,
    }
}

/// Whether `value` has a column, a table or a query.
fn reads(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(reads),
        Value::Object(node) => {
            let kind = member(node, "type");
            matches!(kind, "COLUMN_REF" | "BASE_TABLE" | "SUBQUERY") || node.values().any(reads)
        }
        _ => false,
    }
}
