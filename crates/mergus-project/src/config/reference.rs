//! Secret references (MG-REQ-1008): the inline tables `{ secret = "<name>" }` and
//! `{ file = "<path>" }`, and the deprecated string `secret:<name>`, at the keys of a
//! configuration file that hold one.

use std::ops::Range;

use serde_json::Value;

use super::ConfigKind;
use super::convert::{self, Converted, Segment, dotted};
use crate::{ProjectError, is_valid_name};

/// The key of a reference to a secret by its name.
const SECRET: &str = "secret";

/// The key of a reference to the file that holds the value.
const FILE: &str = "file";

/// The prefix of the deprecated string.
const PREFIX: &str = "secret:";

/// A secret reference, in any of its forms. It never holds a value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SecretForm {
    /// `{ secret = "<name>" }`: the name of a secret.
    Name(String),
    /// `{ file = "<path>" }`: the path of the file that holds the value.
    File(String),
    /// The string `secret:<name>`, deprecated (MG-REQ-1008.2): the name of a secret.
    Deprecated(String),
}

impl SecretForm {
    /// Reads a reference from the value of a key: a table of one key, or a string that is
    /// deprecated or is a table written as text by [`SecretForm::text`]. `None` when it is
    /// none of them.
    #[must_use]
    pub fn of_value(value: &Value) -> Option<Self> {
        match value {
            Value::Object(table) => {
                let mut entries = table.iter();
                let (key, value) = entries.next()?;
                let value = value.as_str()?;
                match key.as_str() {
                    _ if entries.next().is_some() => None,
                    SECRET => is_valid_name(value).then(|| Self::Name(value.to_owned())),
                    FILE => (!value.is_empty()).then(|| Self::File(value.to_owned())),
                    _ => None,
                }
            }
            Value::String(text) => Self::of_text(text),
            _ => None,
        }
    }

    /// Reads a reference from `text`: the deprecated string, or the text of a table.
    #[must_use]
    pub fn of_text(text: &str) -> Option<Self> {
        if let Some(name) = text.strip_prefix(PREFIX) {
            return is_valid_name(name).then(|| Self::Deprecated(name.to_owned()));
        }
        let (key, value) = text
            .strip_prefix("{ ")?
            .strip_suffix(" }")?
            .split_once(" = ")?;
        let value: Value = serde_json::from_str(value).ok()?;
        Self::of_value(&serde_json::json!({ key: value }))
    }

    /// What makes the reference resolve, as the fix of one that does not.
    #[must_use]
    pub fn fix(&self) -> String {
        match self {
            Self::Name(name) | Self::Deprecated(name) => format!("run `mergus secret set {name}`"),
            Self::File(path) => format!("write the secret file `{path}`"),
        }
    }

    /// Writes the reference as the inline table a person writes, the form every message shows
    /// (MG-REQ-1008.3); the deprecated string gives the table that replaces it.
    #[must_use]
    pub fn text(&self) -> String {
        let (key, value) = match self {
            Self::Name(name) | Self::Deprecated(name) => (SECRET, name),
            Self::File(path) => (FILE, path),
        };
        // The escapes of a JSON string are those of a TOML basic string.
        format!("{{ {key} = {} }}", Value::from(value.as_str()))
    }
}

/// A secret reference of a configuration file, and where it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretUse {
    /// The path of the file, as given.
    pub path: String,
    /// The line of the value, from 1.
    pub line: usize,
    /// The key, dotted from the root of the file.
    pub key: String,
    /// The reference.
    pub form: SecretForm,
    /// The bytes of the value in the text of the file, quotes or braces included.
    pub span: Range<usize>,
}

/// Every secret reference of `text`, the configuration file `path` of `kind`, in the order it
/// writes them; none when `text` is not TOML 1.0.
#[must_use]
pub fn secret_references(kind: ConfigKind, path: &str, text: &str) -> Vec<SecretUse> {
    let Some(file) = convert::convert(path, text, &mut Vec::new()) else {
        return Vec::new();
    };
    let mut found: Vec<SecretUse> = reference_keys(kind, &file.value)
        .into_iter()
        .filter_map(|at| {
            let form = SecretForm::of_value(value_at(&file.value, &at)?)?;
            let lines = file.lines.get(&at)?;
            Some(SecretUse {
                path: path.to_owned(),
                line: lines.value,
                key: dotted(&at),
                form,
                span: lines.span.clone(),
            })
        })
        .collect();
    found.sort_by_key(|reference| reference.span.start);
    found
}

/// The keys of `value`, a file of `kind`, that hold a secret reference and are set.
fn reference_keys(kind: ConfigKind, value: &Value) -> Vec<Vec<Segment>> {
    let mut keys = Vec::new();
    let mut push = |at: &[&str]| {
        let at: Vec<Segment> = at
            .iter()
            .map(|key| Segment::Key((*key).to_owned()))
            .collect();
        if value_at(value, &at).is_some() {
            keys.push(at);
        }
    };
    match kind {
        ConfigKind::Folder => {}
        ConfigKind::Source => {
            push(&["connection"]);
            push(&["replica"]);
            // The schema leaves the keys of a REST source open (MG-REQ-0376.7): a deprecated
            // reference is known there by its text, wherever it is.
            if value.get("kind").and_then(Value::as_str) == Some("rest") {
                deprecated_keys(value, &mut Vec::new(), &mut keys);
                keys.sort();
                keys.dedup();
            }
        }
        ConfigKind::Project => {
            push(&["alerts", "webhook"]);
            push(&["alerts", "signing_key"]);
            for zone in ["raw", "gold", "ops"] {
                if value.get(zone).is_some_and(is_cloud) {
                    push(&[zone, "catalog"]);
                }
            }
            let environments = value.get("environments").and_then(Value::as_object);
            for (name, environment) in environments.into_iter().flatten() {
                if environment.get("gold").is_some_and(is_cloud) {
                    push(&["environments", name, "gold", "catalog"]);
                }
            }
        }
    }
    keys
}

/// Adds to `keys` the path of each deprecated reference in `value`, which is at `at`.
fn deprecated_keys(value: &Value, at: &mut Vec<Segment>, keys: &mut Vec<Vec<Segment>>) {
    let children: Vec<(Segment, &Value)> = match value {
        Value::String(text) => {
            if matches!(SecretForm::of_text(text), Some(SecretForm::Deprecated(_))) {
                keys.push(at.clone());
            }
            return;
        }
        Value::Object(table) => table
            .iter()
            .map(|(key, value)| (Segment::Key(key.clone()), value))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, value)| (Segment::Index(index), value))
            .collect(),
        _ => return,
    };
    for (segment, child) in children {
        at.push(segment);
        deprecated_keys(child, at, keys);
        at.pop();
    }
}

/// Whether the catalog of the zone `table` is a PostgreSQL one, given by a secret; the
/// catalog of any other profile is a path (MG-REQ-0521).
fn is_cloud(table: &Value) -> bool {
    table.get("profile").and_then(Value::as_str) == Some("cloud")
}

/// The value at `at`, a path of table keys.
fn value_at<'v>(value: &'v Value, at: &[Segment]) -> Option<&'v Value> {
    at.iter().try_fold(value, |value, segment| match segment {
        Segment::Key(key) => value.get(key),
        Segment::Index(index) => value.get(index),
    })
}

/// The mutable value at `at`, a path of table keys.
fn value_at_mut<'v>(value: &'v mut Value, at: &[Segment]) -> Option<&'v mut Value> {
    at.iter().try_fold(value, |value, segment| match segment {
        Segment::Key(key) => value.get_mut(key),
        Segment::Index(index) => value.get_mut(index),
    })
}

/// Checks the secret references of `file`, the file `path` of `kind`, and writes each valid
/// one as the text of its table, so that both forms of a reference read the same.
///
/// `problems` holds what the file's TOML and schema already gave. The ones about a reference
/// are replaced by one problem that names the file, the line and the key and shows no value:
/// [`ProjectError::MalformedReference`] for a table (MG-REQ-1008.1), an invalid value for
/// anything else.
pub(crate) fn check(
    kind: ConfigKind,
    path: &str,
    file: &mut Converted,
    problems: &mut Vec<ProjectError>,
) {
    for at in reference_keys(kind, &file.value) {
        let Some(value) = value_at_mut(&mut file.value, &at) else {
            continue;
        };
        let key = dotted(&at);
        let line = file.lines.get(&at).map_or(1, |lines| lines.value);
        let child = format!("{key}.");
        let (table, form) = (value.is_object(), SecretForm::of_value(value));
        let before = problems.len();
        problems.retain(|problem| {
            let about = problem.key().is_some_and(|found| {
                found.starts_with(&child) || (found == key && problem.code() == INVALID_VALUE)
            });
            // What a reference holds is its own check, except that it is a literal.
            !about || matches!(problem, ProjectError::Expression { .. })
        });
        match form {
            Some(form) => *value = Value::from(form.text()),
            // The key itself is refused, and its problem stays.
            None if problems.len() == before => {}
            None if table => problems.push(ProjectError::MalformedReference {
                path: path.to_owned(),
                line,
                key,
            }),
            None => problems.push(ProjectError::InvalidValue {
                path: path.to_owned(),
                line,
                key,
                message: "is not a secret reference; write `{ secret = \"<name>\" }` or \
                          `{ file = \"<path>\" }`"
                    .to_owned(),
                suggestion: None,
            }),
        }
    }
}

/// The code of a value its schema refuses.
const INVALID_VALUE: &str = "MG-0305";
