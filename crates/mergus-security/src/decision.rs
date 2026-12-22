//! The PII decisions of a source, its `[pii]` table (MG-REQ-1031), and the key they need.

use std::collections::BTreeMap;

use mergus_ports::{Environment, Keychain};
use mergus_project::{Source, is_dev};
use serde_json::Value;

use crate::{NormalForm, PiiKey, PiiKeyError, pii_key};

/// The decision of one column (MG-REQ-1031).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PiiDecision {
    /// `"block"`: the column is not read and is absent from raw.
    Block,
    /// `"pseudonymize"`, `None`, or `{ pseudonymize = "<form>" }`: its values are replaced by
    /// their pseudonym (MG-REQ-1033). The short form names no form: values are hashed as
    /// cast.
    Pseudonymize(Option<NormalForm>),
    /// `{ allow = true, reason = "…" }`: passes unchanged with the label `pii`.
    Allow,
    /// `{ none = true, reason = "…" }`: not personal; passes unchanged with no label.
    None,
}

/// The label a decision gives a raw column (MG-REQ-1031.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PiiLabel {
    /// `pii`, from `allow`.
    Pii,
    /// `pseudonymized`, from `pseudonymize`.
    Pseudonymized,
}

impl PiiLabel {
    /// The label as it is written: `pii` or `pseudonymized`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pii => "pii",
            Self::Pseudonymized => "pseudonymized",
        }
    }
}

impl PiiDecision {
    /// The label the decision gives the raw column; `None` for `none`, and for `block`,
    /// whose column is absent from raw (MG-REQ-1031.3).
    #[must_use]
    pub const fn label(self) -> Option<PiiLabel> {
        match self {
            Self::Allow => Some(PiiLabel::Pii),
            Self::Pseudonymize(_) => Some(PiiLabel::Pseudonymized),
            Self::Block | Self::None => None,
        }
    }

    /// The decision of a `[pii]` value that `mergus-project` validated; `None` for any other.
    fn parse(value: &Value) -> Option<Self> {
        match value {
            Value::String(text) => match text.as_str() {
                "block" => Some(Self::Block),
                "pseudonymize" => Some(Self::Pseudonymize(None)),
                _ => None,
            },
            Value::Object(object) => {
                if let Some(form) = object.get("pseudonymize").and_then(Value::as_str) {
                    let form = match form {
                        "text" => NormalForm::Text,
                        "email" => NormalForm::Email,
                        "digits" => NormalForm::Digits,
                        _ => return None,
                    };
                    return Some(Self::Pseudonymize(Some(form)));
                }
                let set = |key: &str| object.get(key).and_then(Value::as_bool) == Some(true);
                if set("allow") {
                    Some(Self::Allow)
                } else if set("none") {
                    Some(Self::None)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

/// The decisions of one source, by table, then by column, in the order of their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PiiDecisions {
    tables: BTreeMap<String, BTreeMap<String, PiiDecision>>,
}

impl PiiDecisions {
    /// The decisions of `source`, from its `[pii]` table as `mergus-project` validated it.
    /// A key is `"<table>.<column>"`, split at its first `.`, since a table name holds none.
    #[must_use]
    pub fn of(source: &Source) -> Self {
        let mut tables: BTreeMap<String, BTreeMap<String, PiiDecision>> = BTreeMap::new();
        let Some(pii) = source.file.value.get("pii").and_then(Value::as_object) else {
            return Self { tables };
        };
        for (key, value) in pii {
            let (Some((table, column)), Some(decision)) =
                (key.split_once('.'), PiiDecision::parse(value))
            else {
                continue;
            };
            tables
                .entry(table.to_owned())
                .or_default()
                .insert(column.to_owned(), decision);
        }
        Self { tables }
    }

    /// The decisions of the columns of `table`, by column name; empty when it has none.
    #[must_use]
    pub fn table(&self, table: &str) -> BTreeMap<String, PiiDecision> {
        self.tables.get(table).cloned().unwrap_or_default()
    }

    /// The tables the keys name, in the order of their names.
    pub fn tables(&self) -> impl Iterator<Item = &str> {
        self.tables.keys().map(String::as_str)
    }

    /// Whether any decision is `pseudonymize`, which needs the key `pii_key`
    /// (MG-REQ-1033.1).
    #[must_use]
    pub fn pseudonymizes(&self) -> bool {
        self.tables
            .values()
            .flat_map(BTreeMap::values)
            .any(|decision| matches!(decision, PiiDecision::Pseudonymize(_)))
    }

    /// Whether raw of `environment` needs the pseudonym key: a decision is `pseudonymize` or,
    /// in a `dev-*` environment, `allow` (MG-REQ-1033.1, MG-REQ-1033.4).
    #[must_use]
    pub fn needs_key(&self, environment: &str) -> bool {
        self.pseudonymizes()
            || (is_dev(environment)
                && self
                    .tables
                    .values()
                    .flat_map(BTreeMap::values)
                    .any(|decision| *decision == PiiDecision::Allow))
    }
}

/// Resolves the pseudonym key of the environment `name` once for a run of the project whose
/// sources are `sources`, before any source is read: `None` when no decision needs it
/// (MG-REQ-1033.1, MG-REQ-1033.4).
///
/// # Errors
///
/// Fails with [`PiiKeyError`], `MG-1003`, when a decision needs the key and it is
/// missing or shorter than 32 bytes.
pub fn run_pii_key(
    name: &str,
    sources: &[Source],
    environment: &dyn Environment,
    keychain: &dyn Keychain,
) -> Result<Option<PiiKey>, PiiKeyError> {
    if !sources
        .iter()
        .any(|source| PiiDecisions::of(source).needs_key(name))
    {
        return Ok(None);
    }
    pii_key(name, environment, keychain).map(Some)
}
