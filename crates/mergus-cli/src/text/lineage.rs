//! The tree of `lineage` (MG-REQ-1122.5).

use std::collections::BTreeMap;

use mergus_contracts::{Text, text};
use serde_json::Value;

use super::{recorded, row};

/// What indents a node under the node it is an input or an output of.
const INDENT: &str = "  ";

/// The human output of `document`: an indented tree from the root, each node under the
/// node it is an input of (upstream) or an output of (downstream), with its version and its
/// note (MG-REQ-1122.5).
pub(super) fn tree(document: &Value) -> Vec<Text> {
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
    let mut lines = Vec::new();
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
    lines: &mut Vec<Text>,
) {
    let name = Text::verbatim(format!("{}{id}", INDENT.repeat(path.len())));
    let words = nodes.get(id).into_iter().flat_map(describe);
    lines.push(row(std::iter::once(name).chain(words).collect(), INDENT));
    if path.iter().any(|seen| seen == id) {
        return;
    }
    path.push(id.to_owned());
    for child in children.get(id).into_iter().flatten() {
        branch(child, nodes, children, path, lines);
    }
    path.pop();
}

/// The version, the note, the older inputs of `node` and how far its lineage can be trusted.
fn describe(node: &Value) -> Vec<Text> {
    let version = &node["version"];
    let mut words = Vec::new();
    if let Some(data_version) = version["data_version"].as_str() {
        words.push(Text::verbatim(format!("data_version {data_version}")));
    }
    if let Some(run_id) = version["run_id"].as_str() {
        let finished_at = version["finished_at"].as_str();
        let rows = version["rows"].as_i64().map(|rows| rows.to_string());
        words.push(match (finished_at, rows) {
            (None, None) => text!("cli-load", run_id),
            (Some(finished_at), None) => text!("cli-load-finished", run_id, finished_at),
            (None, Some(rows)) => text!("cli-load-rows", run_id, rows),
            (Some(finished_at), Some(rows)) => {
                text!("cli-load-finished-rows", run_id, finished_at, rows)
            }
        });
    }
    if let Some(note) = node["note"].as_str() {
        words.push(text!("cli-note", note = recorded(note)));
    }
    words.extend(super::status::older(node));
    words.extend(super::status::trust(node));
    words
}

/// The text of `value`, empty when it is not a string.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}
