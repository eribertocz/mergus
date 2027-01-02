//! The catalog that `project.toml` names, changed where it is written and nowhere else.

use mergus_project::toml_to_json;
use serde_json::{Value, json};

/// `text`, the `project.toml` of a project, with its catalog in the PostgreSQL of `secret`, or in
/// SQLite with `None`. `data` is written beside a catalog in PostgreSQL when the file names no
/// place of the data (MG-REQ-0538.5). Every other line stays as it is.
///
/// `None` when the file writes its keys in a way that this change does not know, or gives `prod` a
/// store of its own: a person changes it.
pub(super) fn with_catalog(text: &str, secret: Option<&str>, data: &str) -> Option<String> {
    let before = toml_to_json("code/project.toml", text).ok()?;
    if before.pointer("/environments/prod/warehouse").is_some() {
        return None;
    }
    let (expected, keys) = moved(&before, secret, data)?;
    let changed = rewritten(text, keys);
    let after = toml_to_json("code/project.toml", &changed).ok()?;
    (after == expected).then_some(changed)
}

/// `before` with its catalog moved, and the lines of `[warehouse]` that say so.
fn moved(before: &Value, secret: Option<&str>, data: &str) -> Option<(Value, Vec<String>)> {
    let mut expected = before.clone();
    let names_data = before.pointer("/warehouse/data").is_some();
    let mut keys = Vec::new();
    let table = expected
        .as_object_mut()?
        .entry("warehouse")
        .or_insert_with(|| json!({}))
        .as_object_mut()?;
    match secret {
        Some(secret) => {
            table.insert("catalog".to_owned(), json!({ "secret": secret }));
            keys.push(format!("catalog = {{ secret = {} }}", Value::from(secret)));
            if !names_data {
                table.insert("data".to_owned(), json!(data));
                keys.push(format!("data = {}", Value::from(data)));
            }
        }
        None => {
            table.remove("catalog");
        }
    }
    Some((expected, keys))
}

/// `text` with the lines `keys` in `[warehouse]` and without the catalog that it named.
fn rewritten(text: &str, mut keys: Vec<String>) -> String {
    let mut lines = Vec::new();
    let mut inside = false;
    let mut placed = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed.split('#').next().unwrap_or_default().trim() == "[warehouse]";
            lines.push(line.to_owned());
            if inside {
                lines.append(&mut keys);
                placed = true;
            }
            continue;
        }
        let key = trimmed.split('=').next().unwrap_or_default().trim();
        if !(inside && key == "catalog") {
            lines.push(line.to_owned());
        }
    }
    if !placed && !keys.is_empty() {
        lines.extend([String::new(), "[warehouse]".to_owned()]);
        lines.append(&mut keys);
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::with_catalog;

    /// MG-REQ-0535.2: only the catalog changes in `project.toml`, there and back.
    #[test]
    fn mg_req_0535_only_the_catalog_changes_in_project_toml() {
        let text = "name = \"shop\" # the shop\n\n[warehouse]\nencrypted = false\n\n[files]\n";
        let moved = with_catalog(text, Some("warehouse"), "warehouse/data").unwrap();
        assert_eq!(
            moved,
            "name = \"shop\" # the shop\n\n[warehouse]\ncatalog = { secret = \"warehouse\" }\n\
             data = \"warehouse/data\"\nencrypted = false\n\n[files]\n"
        );
        let back = with_catalog(&moved, None, "warehouse/data").unwrap();
        assert_eq!(
            back,
            "name = \"shop\" # the shop\n\n[warehouse]\ndata = \"warehouse/data\"\n\
             encrypted = false\n\n[files]\n"
        );
    }

    /// MG-REQ-0535.2: a file without the table gets it, and one written in another way is left to
    /// a person.
    #[test]
    fn mg_req_0535_a_project_toml_that_is_not_known_is_not_changed() {
        let moved = with_catalog("name = \"shop\"\n", Some("pg"), "warehouse/data").unwrap();
        assert!(moved.ends_with(
            "\n[warehouse]\ncatalog = { secret = \"pg\" }\ndata = \"warehouse/data\"\n"
        ));
        let inline = "name = \"shop\"\nwarehouse = { encrypted = false }\n";
        assert_eq!(with_catalog(inline, Some("pg"), "warehouse/data"), None);
        let own = "name = \"shop\"\n[environments.prod]\nwarehouse = { location = \"/srv\" }\n";
        assert_eq!(with_catalog(own, Some("pg"), "warehouse/data"), None);
        // One that names no catalog has none to take away.
        assert_eq!(
            with_catalog("name = \"shop\"\n", None, "warehouse/data"),
            None
        );
    }
}
