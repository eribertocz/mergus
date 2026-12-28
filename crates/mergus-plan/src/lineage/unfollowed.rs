//! What to call the part of a query that keeps its lineage from being resolved
//! (MG-REQ-1036.2).

use mergus_contracts::{Text, text};
use serde_json::{Map, Value};

use super::text as member;

/// The first part of the query node `node` that its lineage does not follow, in words; `None`
/// when no single part of the tree says it, as for a name that may be a whole row.
pub(super) fn part(node: &Value) -> Option<Text> {
    let node = node.as_object()?;
    if member(node, "type") == "RECURSIVE_CTE_NODE" {
        return Some(text!("plan-part-recursive"));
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
fn selected(item: &Value) -> Option<Text> {
    let node = item.as_object()?;
    if member(node, "class") == "STAR" && node.get("columns").and_then(Value::as_bool) != Some(true)
    {
        let replaces = items(node.get("replace_list")).next().is_some();
        return replaces.then(|| text!("plan-part-replace"));
    }
    let named = member(node, "class") == "COLUMN_REF" || !member(node, "alias").is_empty();
    expression(item).or_else(|| (!named).then(|| text!("plan-part-unnamed")))
}

/// The part of the expression `value`.
fn expression(value: &Value) -> Option<Text> {
    match value {
        Value::Array(items) => items.iter().find_map(expression),
        Value::Object(node) => match member(node, "class") {
            "SUBQUERY" => Some(text!("plan-part-subquery")),
            "LAMBDA" => Some(text!("plan-part-lambda")),
            "POSITIONAL_REFERENCE" => Some(text!("plan-part-position")),
            "STAR" => Some(text!("plan-part-columns")),
            _ => node.values().find_map(expression),
        },
        _ => None,
    }
}

/// The part of the item `from` of a `FROM` clause.
fn relation(from: &Value) -> Option<Text> {
    let node: &Map<String, Value> = from.as_object()?;
    match member(node, "type") {
        "TABLE_FUNCTION" => Some(text!("plan-part-table-function")),
        "EXPRESSION_LIST" => Some(text!("plan-part-values")),
        _ if items(node.get("column_name_alias")).next().is_some() => {
            Some(text!("plan-part-alias"))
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
