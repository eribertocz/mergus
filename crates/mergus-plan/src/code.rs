//! The `code` of a model in its fingerprint and its definition hash (MG-REQ-1204.1,
//! MG-REQ-1204.2).

use mergus_contracts::canonical_json;
use serde_json::Value;

/// The members of a parsed tree that say where a node is in the text.
const LOCATIONS: [&str; 2] = ["query_location", "query_location_length"];

/// The members that hold what DuckDB keeps in a hash table: the lists of a `*`, and the named
/// parameters of a statement. It writes them in the order of that table, which is not the same
/// on every system.
const UNORDERED: [&str; 5] = [
    "exclude_list",
    "named_param_map",
    "qualified_exclude_list",
    "rename_list",
    "replace_list",
];

/// The `code` of a `.sql` model whose file DuckDB's parser turns into `tree`: the canonical
/// JSON text of the tree with every `query_location` and `query_location_length` member
/// removed (MG-REQ-1204.1), and with the lists that have no order of their own sorted, so that
/// every system gives the same. Comments, whitespace, line ends and the case of keywords
/// therefore leave it unchanged.
#[must_use]
pub fn sql_code(tree: &Value) -> String {
    canonical_json(&normal(tree))
}

/// `value` with every location member removed and every [`UNORDERED`] list sorted, at every
/// depth.
fn normal(value: &Value) -> Value {
    match value {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(name, _)| !LOCATIONS.contains(&name.as_str()))
                .map(|(name, member)| (name.clone(), normal_member(name, member)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(normal).collect()),
        other => other.clone(),
    }
}

/// The normal form of `member`, the member `name` of an object.
fn normal_member(name: &str, member: &Value) -> Value {
    let mut member = normal(member);
    if let Value::Array(items) = &mut member
        && UNORDERED.contains(&name)
    {
        items.sort_by_cached_key(canonical_json);
    }
    member
}
