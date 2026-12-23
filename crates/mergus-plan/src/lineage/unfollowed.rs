//! What to call the part of a query that keeps its lineage from being resolved
//! (MG-REQ-1036.2).

use serde_json::{Map, Value};

use super::text;

/// The first part of the query node `node` that its lineage does not follow, in words; `None`
/// when no single part of the tree says it, as for a name that may be a whole row.
pub(super) fn part(node: &Value) -> Option<&'static str> {
    let node = node.as_object()?;
    if text(node, "type") == "RECURSIVE_CTE_NODE" {
        return Some("a recursive common table expression");
    }
    let ctes = node.get("cte_map").and_then(|ctes| ctes.get("map"));
    let bodies = items(ctes).filter_map(|cte| cte.get("value")?.get("query_node"));
    bodies
        .chain(items(node.get("children")))
        .find_map(part)
        .or_else(|| items(node.get("select_list")).find_map(selected))
        .or_else(|| relation(node.get("from_table")?))
}

/// The part of the item `item` of a select list.
fn selected(item: &Value) -> Option<&'static str> {
    let node = item.as_object()?;
    if text(node, "class") == "STAR" && node.get("columns").and_then(Value::as_bool) != Some(true) {
        let replaces = items(node.get("replace_list")).next().is_some();
        return replaces.then_some("a `*` with `REPLACE`");
    }
    let named = text(node, "class") == "COLUMN_REF" || !text(node, "alias").is_empty();
    expression(item).or((!named).then_some("a column without a name, which `AS` gives"))
}

/// The part of the expression `value`.
fn expression(value: &Value) -> Option<&'static str> {
    match value {
        Value::Array(items) => items.iter().find_map(expression),
        Value::Object(node) => match text(node, "class") {
            "SUBQUERY" => Some("a subquery in the select list"),
            "LAMBDA" => Some("a lambda function"),
            "POSITIONAL_REFERENCE" => Some("a position such as `#1`"),
            "STAR" => Some("`COLUMNS`"),
            _ => node.values().find_map(expression),
        },
        _ => None,
    }
}

/// The part of the item `from` of a `FROM` clause.
fn relation(from: &Value) -> Option<&'static str> {
    let node: &Map<String, Value> = from.as_object()?;
    match text(node, "type") {
        "TABLE_FUNCTION" => Some("a table function in `FROM`"),
        "EXPRESSION_LIST" => Some("a `VALUES` list"),
        _ if items(node.get("column_name_alias")).next().is_some() => {
            Some("a table alias that names its columns, such as `t(a, b)`")
        }
        "SUBQUERY" => part(node.get("subquery")?.get("node")?),
        "JOIN" => ["left", "right"]
            .into_iter()
            .find_map(|side| relation(node.get(side)?)),
        _ => None,
    }
}

/// The items of the array `value`, none when it is no array.
fn items(value: Option<&Value>) -> impl Iterator<Item = &Value> {
    value.and_then(Value::as_array).into_iter().flatten()
}
