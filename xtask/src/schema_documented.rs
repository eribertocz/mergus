//! MG-REQ-0385: every key of `project.toml`, of a folder `mergus.toml` and of
//! `sources/*.toml` documents itself in its JSON Schema, from which the reference of the keys
//! is generated.
//!
//! Every property of a schema, those of `patternProperties` included, carries by itself, not
//! through its `$ref`:
//!
//! - a `description` of one sentence or more, which ends with a period;
//! - `examples`, with at least one value; when the property is a table, the first example is a
//!   table with every key the property requires (MG-REQ-0385.1);
//! - `default`, when its description names one.
//!
//! The tests of this check validate every example and default against its property.

use std::path::Path;

use crate::failure::Failure;
use crate::json::Json;
use crate::workspace;

/// The schemas of the files a person writes, from the root of the repository.
const SCHEMAS: [&str; 3] = [
    "crates/mergus-project/schemas/project.schema.json",
    "crates/mergus-project/schemas/folder.schema.json",
    "crates/mergus-project/schemas/source.schema.json",
];

/// The members of an object schema that hold properties.
const HOLDERS: [&str; 2] = ["properties", "patternProperties"];

/// The `schema-documented` check.
///
/// # Errors
///
/// Fails with one line per lack of a property, or if a schema cannot be read or is not JSON.
pub(crate) fn check(root: &Path) -> Result<(), Failure> {
    Failure::from_problems("schema-documented", &problems(root)?)
}

/// Lists every property of the schemas under `root` that does not document itself.
///
/// # Errors
///
/// Fails if a schema cannot be read or is not JSON.
fn problems(root: &Path) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    for path in SCHEMAS {
        let schema = Json::parse(&workspace::read(&root.join(path))?)?;
        for problem in undocumented(&schema) {
            problems.push(format!("{path}: {problem}"));
        }
    }
    Ok(problems)
}

/// Every property of `schema` that lacks a part of its documentation, and what it lacks.
fn undocumented(schema: &Json) -> Vec<String> {
    let mut problems = Vec::new();
    visit(schema, "#", &mut |at, property| {
        for lack in lacks(schema, property) {
            problems.push(format!("`{at}` {lack}"));
        }
    });
    problems
}

/// Calls `found` with the pointer and the schema of each property inside `node`, which is at
/// `at`. The values of `default` and `examples` are not schemas.
fn visit(node: &Json, at: &str, found: &mut dyn FnMut(&str, &Json)) {
    for (index, item) in node.items().iter().enumerate() {
        visit(item, &format!("{at}/{index}"), found);
    }
    for (key, member) in node.members() {
        let at = format!("{at}/{key}");
        if HOLDERS.contains(&key.as_str()) {
            for (name, property) in member.members() {
                let at = format!("{at}/{name}");
                found(&at, property);
                visit(property, &at, found);
            }
        } else if !["default", "examples", "const", "enum"].contains(&key.as_str()) {
            visit(member, &at, found);
        }
    }
}

/// What `property`, a property of `schema`, lacks.
fn lacks(schema: &Json, property: &Json) -> Vec<String> {
    let mut lacks = Vec::new();
    let description = property
        .get("description")
        .and_then(Json::as_str)
        .unwrap_or_default();
    if !description.trim_end().ends_with('.') {
        lacks.push("has no `description` that is a sentence".to_owned());
    }
    if names_default(description) && property.get("default").is_none() {
        lacks.push("names its default only in its `description`; add `default`".to_owned());
    }
    let examples = property.get("examples").map_or(&[][..], Json::items);
    let Some(first) = examples.first() else {
        lacks.push("has no `examples`".to_owned());
        return lacks;
    };
    let target = follow(schema, property);
    if target.get("type").and_then(Json::as_str) == Some("object") {
        let required = target.get("required").map_or(&[][..], Json::items);
        let missing: Vec<&str> = required
            .iter()
            .filter_map(Json::as_str)
            .filter(|key| first.get(key).is_none())
            .collect();
        if !matches!(first, Json::Object(_)) {
            lacks.push("is a table, and its first example is not one".to_owned());
        } else if !missing.is_empty() {
            let missing = missing.join("`, `");
            lacks.push(format!(
                "has a first example without its required `{missing}`"
            ));
        }
    }
    lacks
}

/// Whether `description` says what the value is when the key is not set.
fn names_default(description: &str) -> bool {
    ["by default", "the default"]
        .iter()
        .any(|words| description.contains(words))
}

/// The schema `node` refers to with `$ref`, or `node` itself.
fn follow<'s>(schema: &'s Json, node: &'s Json) -> &'s Json {
    node.get("$ref")
        .and_then(Json::as_str)
        .and_then(|target| target.strip_prefix("#/"))
        .and_then(|path| path.split('/').try_fold(schema, |node, key| node.get(key)))
        .unwrap_or(node)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::{Json, SCHEMAS, undocumented, visit};

    /// The root of the repository.
    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    /// The problems of a schema whose one property is `property`.
    fn found(property: &Value) -> Vec<String> {
        let schema = json!({
            "properties": { "key": property },
            "$defs": { "table": { "type": "object", "required": ["name"] } }
        });
        undocumented(&Json::parse(&schema.to_string()).unwrap())
    }

    #[test]
    fn mg_req_0385_schema_documented() {
        let whole = json!({ "description": "A key.", "default": 1, "examples": [2] });
        assert_eq!(found(&whole), Vec::<String>::new());
        let cases = [
            (json!({ "examples": [2] }), "has no `description`"),
            (
                json!({ "description": "A key", "examples": [2] }),
                "has no `description`",
            ),
            (json!({ "description": "A key." }), "has no `examples`"),
            (
                json!({ "description": "A key.", "examples": [] }),
                "has no `examples`",
            ),
            (
                json!({ "description": "A key, 1 by default.", "examples": [2] }),
                "names its default",
            ),
            (
                json!({ "description": "A table.", "$ref": "#/$defs/table", "examples": ["x"] }),
                "first example is not one",
            ),
            (
                json!({ "description": "A table.", "$ref": "#/$defs/table", "examples": [{}] }),
                "without its required `name`",
            ),
        ];
        for (property, lack) in cases {
            let problems = found(&property);
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert!(
                problems[0].starts_with("`#/properties/key`"),
                "{problems:?}"
            );
            assert!(problems[0].contains(lack), "{problems:?}");
        }
        // By its name, as `cargo xtask schema-documented` runs it.
        crate::check("schema-documented").unwrap();
    }

    /// A key of a file that lacks its documentation fails the check, with the name of the file.
    #[test]
    fn mg_req_0385_a_key_without_documentation_fails() {
        let name = format!("mergus-xtask-{}-schemas", std::process::id());
        let dir = std::env::temp_dir().join(name);
        for path in SCHEMAS {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "{\"properties\": {\"key\": {}}}").unwrap();
        }
        let failure = format!("{:?}", super::check(&dir).unwrap_err());
        std::fs::remove_dir_all(&dir).unwrap();
        for path in SCHEMAS {
            assert!(
                failure.contains(&format!("{path}: `#/properties/key`")),
                "{failure}"
            );
        }
    }

    /// MG-REQ-0385: every example and every default is a value its property accepts, inside
    /// the property, in a `patternProperties` and in a definition alike.
    #[test]
    fn mg_req_0385_examples_are_valid() {
        let mut checked = 0;
        for path in SCHEMAS {
            let text = std::fs::read_to_string(root().join(path)).unwrap();
            let schema: Value = serde_json::from_str(&text).unwrap();
            visit(&Json::parse(&text).unwrap(), "#", &mut |at, property| {
                let property: Value = serde_json::from_str(&json_text(property)).unwrap();
                let mut alone = property.clone();
                alone["$defs"] = schema["$defs"].clone();
                let validator = jsonschema::draft202012::new(&alone).unwrap();
                let examples = property["examples"].as_array().unwrap();
                for value in examples.iter().chain(property.get("default")) {
                    let errors: Vec<String> = validator
                        .iter_errors(value)
                        .map(|error| error.to_string())
                        .collect();
                    assert_eq!(errors, Vec::<String>::new(), "{path} {at}: {value}");
                    checked += 1;
                }
            });
        }
        assert!(checked > 200, "{checked} values");
    }

    /// The text of `value`, for the reader of `serde_json`.
    fn json_text(value: &Json) -> String {
        match value {
            Json::Null => "null".to_owned(),
            Json::Bool(flag) => flag.to_string(),
            Json::Number(text) => text.clone(),
            Json::String(text) => Value::from(text.as_str()).to_string(),
            Json::Array(items) => {
                let items: Vec<String> = items.iter().map(json_text).collect();
                format!("[{}]", items.join(","))
            }
            Json::Object(members) => {
                let members: Vec<String> = members
                    .iter()
                    .map(|(key, value)| {
                        format!("{}:{}", Value::from(key.as_str()), json_text(value))
                    })
                    .collect();
                format!("{{{}}}", members.join(","))
            }
        }
    }
}
