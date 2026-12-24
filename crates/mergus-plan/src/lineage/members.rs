//! The members of each node of the parser's tree that the lineage reads or may ignore
//! (MG-REQ-1035.3). A node with any other member does not resolve: a later DuckDB may say
//! there that a column has another name or comes from elsewhere.

use serde_json::{Map, Value};

/// The members of every expression.
const EXPRESSION: [&str; 5] = [
    "class",
    "type",
    "alias",
    "query_location",
    "query_location_length",
];

/// The members of every item of a `FROM` clause.
const FROM: [&str; 5] = [
    "type",
    "alias",
    "sample",
    "query_location",
    "query_location_length",
];

/// The members of a function call and of a window function.
const CALL: [&str; 7] = [
    "function_name",
    "schema",
    "catalog",
    "distinct",
    "arguments",
    "qualified_name",
    "is_legacy_function_call",
];

/// The kinds of expression whose input columns are those of the expressions under them, each
/// with its own members. Any other kind leaves the model opaque (MG-REQ-1035.3): a subquery, a
/// lambda, a position such as `#1`, or one a later DuckDB adds.
const EXPRESSIONS: [(&str, &[&str]); 13] = [
    ("BETWEEN", &["input", "lower", "upper"]),
    ("CASE", &["case_checks", "else_expr"]),
    ("CAST", &["child", "try_cast", "type_expr"]),
    ("COLLATE", &["child", "collation"]),
    ("COLUMN_REF", &["column_names"]),
    ("COMPARISON", &["left", "right"]),
    ("CONJUNCTION", &["children"]),
    ("CONSTANT", &["literal"]),
    (
        "FUNCTION",
        &["filter", "order_bys", "is_operator", "export_state"],
    ),
    ("OPERATOR", &["children"]),
    ("PARAMETER", &["identifier"]),
    (
        "TYPE",
        &[
            "catalog",
            "schema",
            "type_name",
            "children",
            "qualified_name",
        ],
    ),
    (
        "WINDOW",
        &[
            "partitions",
            "orders",
            "start",
            "end",
            "start_expr",
            "end_expr",
            "offset_expr",
            "default_expr",
            "ignore_nulls",
            "has_ignore_nulls",
            "filter_expr",
            "exclude_clause",
            "arg_orders",
        ],
    ),
];

/// The members of the parts of an expression that are no expression: a branch of `CASE`, an
/// argument, an item of `ORDER BY`, a qualified name.
const PARTS: [&str; 9] = [
    "when_expr",
    "then_expr",
    "name",
    "expression",
    "type",
    "null_order",
    "orders",
    "path",
    "alias",
];

/// The members of a `*`.
const STAR: [&str; 7] = [
    "relation_name",
    "exclude_list",
    "qualified_exclude_list",
    "rename_list",
    "replace_list",
    "columns",
    "expr",
];

/// The kinds of item of a `FROM` clause that resolve, each with its own members.
const RELATIONS: [(&str, &[&str]); 4] = [
    ("EMPTY", &[]),
    (
        "BASE_TABLE",
        &[
            "catalog_name",
            "schema_name",
            "table_name",
            "column_name_alias",
            "at_clause",
            "qualified_name",
        ],
    ),
    ("SUBQUERY", &["subquery", "column_name_alias"]),
    (
        "JOIN",
        &[
            "left",
            "right",
            "condition",
            "join_type",
            "ref_type",
            "using_columns",
            "delim_flipped",
            "duplicate_eliminated_columns",
            "is_implicit",
            "ranking_expression",
            "nearest_count",
            "nearest_order_type",
            "nearest_approx",
        ],
    ),
];

/// The members of a `SELECT` and of a set operation.
const QUERY: [&str; 20] = [
    "type",
    "modifiers",
    "cte_map",
    "select_list",
    "from_table",
    "where_clause",
    "group_expressions",
    "group_sets",
    "aggregate_handling",
    "having",
    "sample",
    "qualify",
    "setop_type",
    "left",
    "right",
    "setop_all",
    "children",
    "node",
    "named_param_map",
    "map",
];

/// The members of a common table expression.
const CTE: [&str; 5] = [
    "aliases",
    "materialized",
    "key_targets",
    "payload_aggregates",
    "query_node",
];

/// Whether every member of `node` is in one of `lists`.
fn all_in(node: &Map<String, Value>, lists: &[&[&str]]) -> Option<()> {
    node.keys()
        .all(|key| lists.iter().any(|list| list.contains(&key.as_str())))
        .then_some(())
}

/// The members `kinds` gives `kind`; `None` when it does not have it.
fn own<'a>(kinds: &[(&str, &'a [&'a str])], kind: &str) -> Option<&'a [&'a str]> {
    let found = kinds.iter().find(|(name, _)| *name == kind)?;
    Some(found.1)
}

/// `None` when the kind `class` of the expression `node`, or a member of it, is not known.
pub(super) fn expression(node: &Map<String, Value>, class: &str) -> Option<()> {
    let own = own(&EXPRESSIONS, class)?;
    let call: &[&str] = match class {
        "FUNCTION" | "WINDOW" => &CALL,
        _ => &[],
    };
    all_in(node, &[&EXPRESSION, own, call])
}

/// `None` when a member of `node`, a part of an expression, is not known.
pub(super) fn part(node: &Map<String, Value>) -> Option<()> {
    all_in(node, &[&PARTS])
}

/// `None` when a member of the `*` `node` is not known.
pub(super) fn star(node: &Map<String, Value>) -> Option<()> {
    all_in(node, &[&EXPRESSION, &STAR])
}

/// `None` when the kind `kind` of the `FROM` item `node`, or a member of it, is not known.
pub(super) fn relation(node: &Map<String, Value>, kind: &str) -> Option<()> {
    all_in(node, &[&FROM, own(&RELATIONS, kind)?])
}

/// `None` when a member of `node`, a query or a statement, is not known.
pub(super) fn query(node: &Map<String, Value>) -> Option<()> {
    all_in(node, &[&QUERY])
}

/// `None` when a member of the common table expression `node` is not known.
pub(super) fn cte(node: &Map<String, Value>) -> Option<()> {
    all_in(node, &[&CTE])
}

/// The array of the member `key` of `node`, empty when it has none; `None` when it is anything
/// else.
pub(super) fn list<'a>(node: &'a Map<String, Value>, key: &str) -> Option<&'a [Value]> {
    match node.get(key) {
        None | Some(Value::Null) => Some(&[]),
        Some(value) => value.as_array().map(Vec::as_slice),
    }
}

/// The key and the value of `entry`, one of a map of the tree; `None` when it has another
/// member.
pub(super) fn pair(entry: &Value) -> Option<(&Value, &Value)> {
    let entry = entry.as_object().filter(|entry| entry.len() == 2)?;
    Some((entry.get("key")?, entry.get("value")?))
}
