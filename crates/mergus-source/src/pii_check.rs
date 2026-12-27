//! The checks of the `[pii]` table of a source file (MG-REQ-1031.1, MG-REQ-1031.4,
//! MG-REQ-1031.5), made before any source is read.

use mergus_contracts::{Text, text};
use mergus_project::Source;
use serde_json::{Map, Value};

use crate::SourceProblem;
use crate::options::delete_column;

/// The problems of the `[pii]` table of `source`, whose file is `object`; `line` gives the
/// line of a key path.
pub(crate) fn pii_problems(
    source: &Source,
    object: &Map<String, Value>,
    line: &dyn Fn(&[&str]) -> usize,
) -> Vec<SourceProblem> {
    let Some(pii) = object.get("pii").and_then(Value::as_object) else {
        return Vec::new();
    };
    let tables = object.get("tables").and_then(Value::as_object);
    let not_copied = not_copied(object);
    let mut problems = Vec::new();
    for (key, decision) in pii {
        let Some((table, column)) = key.split_once('.') else {
            continue;
        };
        let at = Key {
            path: source.file.path.clone(),
            line: line(&["pii", key]),
            source_name: source.name.clone(),
            key: key.clone(),
        };
        let Some(options) = tables.and_then(|tables| tables.get(table)) else {
            problems.push(at.unknown(table));
            continue;
        };
        if !removes(decision) {
            continue;
        }
        if let Some(how) = not_copied {
            problems.push(at.not_copied(how));
        } else if let Some(role) = role(options, column) {
            problems.push(at.structural(table, column, role));
        }
    }
    problems
}

/// Where a `[pii]` key is: the problems it can have.
struct Key {
    path: String,
    line: usize,
    source_name: String,
    key: String,
}

impl Key {
    /// MG-REQ-1031.1: it names no declared table.
    fn unknown(self, table: &str) -> SourceProblem {
        SourceProblem::PiiUnknownTable {
            path: self.path,
            line: self.line,
            source_name: self.source_name,
            key: self.key,
            table: table.to_owned(),
        }
    }

    /// MG-REQ-1031.5: its source is not copied into raw.
    fn not_copied(self, how: &'static str) -> SourceProblem {
        SourceProblem::PiiNotCopied {
            path: self.path,
            line: self.line,
            source_name: self.source_name,
            key: self.key,
            how,
        }
    }

    /// MG-REQ-1031.4: it removes a column Mergus needs.
    fn structural(self, table: &str, column: &str, role: Text) -> SourceProblem {
        SourceProblem::PiiOnStructuralColumn {
            path: self.path,
            line: self.line,
            source_name: self.source_name,
            key: self.key,
            table: table.to_owned(),
            column: column.to_owned(),
            role,
        }
    }
}

/// Whether `decision` keeps the column's values out of raw: `block` or `pseudonymize`.
fn removes(decision: &Value) -> bool {
    match decision {
        Value::String(text) => text == "block" || text == "pseudonymize",
        Value::Object(object) => object.contains_key("pseudonymize"),
        _ => false,
    }
}

/// How a source is not copied into raw, as written in its file: `mode = "connect"`,
/// `mode = "live"` or `raw = false`; `None` for a source copied into raw (MG-REQ-1031.5).
fn not_copied(object: &Map<String, Value>) -> Option<&'static str> {
    match object.get("mode").and_then(Value::as_str) {
        Some("connect") => return Some("mode = \"connect\""),
        Some("live") => return Some("mode = \"live\""),
        _ => {}
    }
    (object.get("raw").and_then(Value::as_bool) == Some(false)).then_some("raw = false")
}

/// What Mergus uses `column` of a table with `options` for: its `key`, its `incremental`
/// column or its delete column; `None` for any other column (MG-REQ-1031.4).
fn role(options: &Value, column: &str) -> Option<Text> {
    let named = |value: Option<&Value>| match value {
        Some(Value::String(name)) => name == column,
        Some(Value::Array(names)) => names.iter().any(|name| name.as_str() == Some(column)),
        _ => false,
    };
    if named(options.get("key")) {
        return Some(text!("source-role-key"));
    }
    if named(options.get("incremental")) {
        return Some(text!("source-role-incremental"));
    }
    (options.get("deletes").and_then(delete_column) == Some(column))
        .then(|| text!("source-role-delete"))
}
