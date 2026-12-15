//! The `code` of a model in its fingerprint and its definition hash (MG-REQ-1204.1,
//! MG-REQ-1204.2).

use mergus_contracts::canonical_json;
use serde_json::Value;

/// The members of a parsed tree that say where a node is in the text.
const LOCATIONS: [&str; 2] = ["query_location", "query_location_length"];

/// The `code` of a `.sql` model whose file DuckDB's parser turns into `tree`: the canonical
/// JSON text of the tree with every `query_location` and `query_location_length` member
/// removed (MG-REQ-1204.1). Comments, whitespace, line ends and the case of keywords
/// therefore leave it unchanged.
#[must_use]
pub fn sql_code(tree: &Value) -> String {
    canonical_json(&without_locations(tree))
}

/// `value` with every location member removed, at every depth.
fn without_locations(value: &Value) -> Value {
    match value {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(name, _)| !LOCATIONS.contains(&name.as_str()))
                .map(|(name, member)| (name.clone(), without_locations(member)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_locations).collect()),
        other => other.clone(),
    }
}
