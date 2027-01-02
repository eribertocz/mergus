//! The tree that DuckDB makes of a text.

use std::collections::BTreeSet;

use mergus_ports::{PortError, SqlParser, message};
use serde_json::{Map, Value};

use crate::LayoutError;
use crate::pauta::comparable;

/// The tree of `text` that `parser` gives.
pub(super) fn parse(text: &str, parser: &dyn SqlParser) -> Result<Value, LayoutError> {
    serde_json::from_str(&parser.parse(text)?).map_err(|error| {
        LayoutError::Port(PortError::Failed(message!(
            "project-ports-tree",
            error = error.to_string()
        )))
    })
}

/// Whether `tree` is the error of a text without a tree.
pub(super) fn is_error(tree: &Value) -> bool {
    tree.get("error").and_then(Value::as_bool) != Some(false)
}

/// Whether `tree` is the error of a text that is not SQL, and not of a statement that is no query.
pub(super) fn is_not_sql(tree: &Value) -> bool {
    tree.get("error_type").and_then(Value::as_str) == Some("parser")
}

/// Whether `node` names its table with no schema and no catalog.
pub(super) fn is_bare(node: &Map<String, Value>) -> bool {
    let is_empty = |key: &str| member(node, key).is_empty();
    is_empty("catalog_name") && is_empty("schema_name")
}

/// The text of the key `key` of `node`, empty when it has none.
pub(super) fn member<'a>(node: &'a Map<String, Value>, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Adds to `found` the names that `value` gives to columns.
pub(super) fn aliases(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| aliases(item, found)),
        Value::Object(node) => {
            let alias = member(node, "alias");
            if !alias.is_empty() {
                found.insert(comparable(alias));
            }
            node.values().for_each(|child| aliases(child, found));
        }
        _ => {}
    }
}
