//! The constructs that make the SQL of an `expect` read outside the row it tests
//! (MG-REQ-0807), found on the nodes of its `SqlParser` tree.

use mergus_contracts::{Text, text};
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
pub(crate) fn outside(node: &Map<String, Value>) -> Option<Text> {
    let member = |key: &str| node.get(key).and_then(Value::as_str).unwrap_or_default();
    match (member("class"), member("type")) {
        ("SUBQUERY", _) => Some(text!("quality-a-subquery")),
        ("FUNCTION", _) => Some(member("function_name"))
            .filter(|name| STATEFUL.contains(&name.to_ascii_lowercase().as_str()))
            .map(|name| text!("quality-the-function", name)),
        ("", "TABLE_FUNCTION") => Some(text!("quality-a-table-function")),
        ("", kind) if TABLES.contains(&kind) => Some(text!("quality-a-table-reference", kind)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::outside;

    #[test]
    fn mg_req_0807_1_each_node_that_reads_outside_the_row_is_named() {
        let named = |node: serde_json::Value| {
            let found = node.as_object().and_then(outside);
            found.map(|construct| construct.to_string())
        };
        for (node, construct) in [
            (
                json!({"class": "SUBQUERY", "type": "SUBQUERY"}),
                "a subquery",
            ),
            (json!({"type": "TABLE_FUNCTION"}), "a table function"),
            (
                json!({"type": "BASE_TABLE"}),
                "a table reference (BASE_TABLE)",
            ),
        ] {
            assert_eq!(named(node).as_deref(), Some(construct));
        }
        assert_eq!(named(json!({"type": "SELECT_NODE"})), None);
        assert_eq!(named(json!({"class": "CONSTANT"})), None);
    }
}
