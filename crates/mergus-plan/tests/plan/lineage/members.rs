//! What a later DuckDB may add to the tree of a query: the lineage follows no node with a
//! member it does not know (MG-REQ-1035.3).

use mergus_plan::{ColumnLineage, column_lineage};
use mergus_ports::SqlParser as _;
use mergus_ports::real::RealSqlParser;
use serde_json::{Value, json};

use super::queries::FOLLOWED;

/// The members whose values pass no column on, or are a constant.
const IGNORED: [&str; 12] = [
    "at_clause",
    "condition",
    "duplicate_eliminated_columns",
    "group_expressions",
    "group_sets",
    "having",
    "literal",
    "modifiers",
    "named_param_map",
    "qualify",
    "sample",
    "where_clause",
];

/// The lists that change which columns a relation or a `*` has, or their names.
const LISTS: [&str; 8] = [
    "aliases",
    "column_name_alias",
    "exclude_list",
    "map",
    "qualified_exclude_list",
    "rename_list",
    "replace_list",
    "using_columns",
];

/// Adds to `found` the pointer of every object under `value`, at `pointer`, that the lineage
/// reads, and of every one of [`LISTS`].
fn nodes(value: &Value, pointer: &str, found: &mut (Vec<String>, Vec<String>)) {
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                nodes(item, &format!("{pointer}/{index}"), found);
            }
        }
        Value::Object(node) => {
            found.0.push(pointer.to_owned());
            for (key, child) in node {
                let is_table_name = key == "qualified_name" && node["type"] == "BASE_TABLE";
                let pointer = format!("{pointer}/{key}");
                if LISTS.contains(&key.as_str()) {
                    found.1.push(pointer.clone());
                }
                if !IGNORED.contains(&key.as_str()) && !is_table_name {
                    nodes(child, &pointer, found);
                }
            }
        }
        _ => {}
    }
}

/// Whether the lineage of `tree` is followed once `change` changed the value at `pointer`.
fn is_followed(tree: &Value, pointer: &str, change: impl Fn(&mut Value)) -> bool {
    let mut tree = tree.clone();
    change(tree.pointer_mut(pointer).unwrap());
    matches!(column_lineage(&tree), ColumnLineage::Resolved(_))
}

#[test]
fn mg_req_1035_a_node_with_an_unknown_member_is_not_followed() {
    let parser = RealSqlParser::new();
    let mut wrong = Vec::new();
    for (query, _) in FOLLOWED {
        let tree: Value = serde_json::from_str(&parser.parse(query).unwrap()).unwrap();
        assert!(is_followed(&tree, "", |_| {}), "{query}");
        let mut found = (Vec::new(), Vec::new());
        nodes(&tree["statements"], "/statements", &mut found);
        let (objects, lists) = found;
        assert!(!objects.is_empty() && !lists.is_empty(), "{query}");
        for pointer in objects {
            if is_followed(&tree, &pointer, |node| node["later"] = json!([])) {
                wrong.push(format!("{query}: a new member of {pointer}"));
            }
        }
        for pointer in lists {
            if is_followed(&tree, &pointer, |list| *list = json!({ "a": "b" })) {
                wrong.push(format!("{query}: another form of {pointer}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
