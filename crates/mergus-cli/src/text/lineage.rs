//! The tree of `lineage` (MG-REQ-1122.5).

use std::collections::BTreeMap;

use serde_json::Value;

/// What indents a node under the node it is an input or an output of.
const INDENT: &str = "  ";

/// The human output of `document`: an indented tree from the root, each node under the
/// node it is an input of (upstream) or an output of (downstream), with its version and its
/// note (MG-REQ-1122.5).
pub(super) fn tree(document: &Value) -> String {
    let value = document;
    let list = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    let nodes: BTreeMap<String, Value> = list("nodes")
        .into_iter()
        .map(|node| (text(&node["id"]), node))
        .collect();
    let upstream = value["direction"] == "upstream";
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for edge in list("edges") {
        let (from, to) = (text(&edge["from"]), text(&edge["to"]));
        let (parent, child) = if upstream { (to, from) } else { (from, to) };
        children.entry(parent).or_default().push(child);
    }
    let mut lines = String::new();
    let mut path = Vec::new();
    branch(
        &text(&value["root"]),
        &nodes,
        &children,
        &mut path,
        &mut lines,
    );
    lines
}

/// Writes the line of `id` at the depth of `path`, then its children; a node already on
/// `path` is not followed again.
fn branch(
    id: &str,
    nodes: &BTreeMap<String, Value>,
    children: &BTreeMap<String, Vec<String>>,
    path: &mut Vec<String>,
    lines: &mut String,
) {
    lines.push_str(&INDENT.repeat(path.len()));
    lines.push_str(id);
    if let Some(node) = nodes.get(id) {
        lines.push_str(&describe(node));
    }
    lines.push('\n');
    if path.iter().any(|seen| seen == id) {
        return;
    }
    path.push(id.to_owned());
    for child in children.get(id).into_iter().flatten() {
        branch(child, nodes, children, path, lines);
    }
    path.pop();
}

/// The version and the note of `node`, each after two spaces.
fn describe(node: &Value) -> String {
    let version = &node["version"];
    let mut words = Vec::new();
    if let Some(data_version) = version["data_version"].as_str() {
        words.push(format!("data_version {data_version}"));
    }
    if let Some(run_id) = version["run_id"].as_str() {
        let mut load = format!("load {run_id}");
        if let Some(finished_at) = version["finished_at"].as_str() {
            load.push_str(&format!(" finished {finished_at}"));
        }
        if let Some(rows) = version["rows"].as_i64() {
            load.push_str(&format!(", {rows} rows"));
        }
        words.push(load);
    }
    if let Some(note) = node["note"].as_str() {
        words.push(format!("({note})"));
    }
    words.iter().map(|word| format!("  {word}")).collect()
}

/// The text of `value`, empty when it is not a string.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}
