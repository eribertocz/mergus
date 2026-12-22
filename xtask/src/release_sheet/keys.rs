//! The keys of `project.toml`, which no minor version renames or removes (MG-REQ-1629.6).

use std::collections::BTreeSet;

use crate::json::Json;

/// The keywords whose schemas describe the same value as the schema that holds them.
const SAME_VALUE: [&str; 6] = ["oneOf", "anyOf", "allOf", "if", "then", "else"];

/// The keys that `schema` defines, as dotted paths. `[]` is an item of a list and `*` a key
/// the user chooses.
pub(super) fn keys(schema: &Json) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    walk(schema, schema, "", &mut Vec::new(), &mut found);
    found
}

fn walk<'a>(
    root: &'a Json,
    node: &'a Json,
    path: &str,
    open: &mut Vec<&'a str>,
    found: &mut BTreeSet<String>,
) {
    if let Some(name) = node.get("$ref").and_then(Json::as_str) {
        // A definition that holds itself adds no key the first visit did not add.
        if !open.contains(&name) {
            let target = name
                .strip_prefix("#/$defs/")
                .and_then(|name| root.get("$defs")?.get(name));
            if let Some(target) = target {
                open.push(name);
                walk(root, target, path, open, found);
                open.pop();
            }
        }
    }
    for (name, property) in node.get("properties").map_or(&[][..], Json::members) {
        let path = join(path, name);
        walk(root, property, &path, open, found);
        found.insert(path);
    }
    if let Some(items) = node.get("items") {
        walk(root, items, &format!("{path}[]"), open, found);
    }
    let patterns = node.get("patternProperties").map_or(&[][..], Json::members);
    let free = patterns
        .iter()
        .map(|(_, value)| value)
        .chain(node.get("additionalProperties"));
    for value in free {
        walk(root, value, &join(path, "*"), open, found);
    }
    for keyword in SAME_VALUE {
        if let Some(schemas) = node.get(keyword) {
            let single = std::slice::from_ref(schemas);
            let schemas = match schemas {
                Json::Array(items) => items,
                _ => single,
            };
            for schema in schemas {
                walk(root, schema, path, open, found);
            }
        }
    }
}

fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
}
