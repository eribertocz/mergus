//! The constructs that make the SQL of an `expr` read outside the row it tests
//! (MG-REQ-0807), found on the nodes of its `SqlParser` tree.

use serde_json::{Map, Value};

/// The functions that read state outside the row, without case (MG-REQ-0807.2). The clock
/// and random functions of MG-REQ-0804 keep their own error.
const STATEFUL: [&str; 6] = [
    "getenv",
    "nextval",
    "currval",
    "setseed",
    "current_setting",
    "getvariable",
];

/// The kinds of table reference of DuckDB's tree, other than the empty `FROM` and the table
/// function. A node of these kinds has no `class`, unlike an expression.
const TABLES: [&str; 9] = [
    "BASE_TABLE",
    "SUBQUERY",
    "JOIN",
    "EXPRESSION_LIST",
    "CTE",
    "PIVOT",
    "SHOW_REF",
    "COLUMN_DATA",
    "DELIM_GET",
];

/// The construct of `node` that reads outside the row, as the error names it: a subquery, a
/// table function, a table reference (MG-REQ-0807.1) or a call of [`STATEFUL`]
/// (MG-REQ-0807.2).
pub(crate) fn outside(node: &Map<String, Value>) -> Option<String> {
    let text = |key: &str| node.get(key).and_then(Value::as_str).unwrap_or_default();
    match (text("class"), text("type")) {
        ("SUBQUERY", _) => Some("a subquery".to_owned()),
        ("FUNCTION", _) => Some(text("function_name"))
            .filter(|name| STATEFUL.contains(&name.to_ascii_lowercase().as_str()))
            .map(|name| format!("the function `{name}`")),
        ("", "TABLE_FUNCTION") => Some("a table function".to_owned()),
        ("", kind) if TABLES.contains(&kind) => Some(format!("a table reference ({kind})")),
        _ => None,
    }
}
