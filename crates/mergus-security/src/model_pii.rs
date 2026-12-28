//! The `pii` option of a model: its `none` and `allow` entries (MG-REQ-1035.4, MG-REQ-1035.5,
//! MG-REQ-1036).

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::{BTreeMap, BTreeSet};

use mergus_project::{Effective, ModelOptions};
use serde_json::Value;

/// One entry of a model's `pii` option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PiiEntry {
    /// `{ none = true, reason = "…" }`: the column's labels are removed (MG-REQ-1035.4).
    None,
    /// `{ allow = true, reason = "…" }`: the gold column may carry `pii` (MG-REQ-1036).
    Allow,
}

/// The entries of a model's `pii` option, by column as written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPii {
    entries: BTreeMap<String, PiiEntry>,
}

/// A `pii` entry that is not valid (MG-REQ-1035.5).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PiiOptionError {
    /// `MG-1011`: the entry does not hold exactly one of `none = true` or `allow = true` and a
    /// non-empty `reason`.
    Malformed {
        /// The model.
        model: String,
        /// The column the entry names.
        column: String,
    },
    /// `MG-1012`: the entry names a column that is not an output column of the model.
    UnknownColumn {
        /// The model.
        model: String,
        /// The column the entry names.
        column: String,
    },
}

impl PiiOptionError {
    /// Returns the `MG-####` code of the error: `MG-1011` or `MG-1012`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Malformed { .. } => "MG-1011",
            Self::UnknownColumn { .. } => "MG-1012",
        }
    }
}

impl Told for PiiOptionError {
    fn text(&self) -> Text {
        match self {
            Self::Malformed { model, column } => text!("security-malformed", model, column),
            Self::UnknownColumn { model, column } => {
                text!("security-unknown-column", model, column)
            }
        }
    }
}

displayed!(PiiOptionError);

impl ModelPii {
    /// The entries of the `pii` option of `options`, set only in the model's own section
    /// (MG-REQ-1035.5); none when it has no such option.
    ///
    /// # Errors
    ///
    /// Fails with one [`PiiOptionError::Malformed`] per entry that holds neither or both of
    /// `none = true` and `allow = true`, another key, or no non-empty `reason`.
    pub fn of(options: &ModelOptions) -> Result<Self, Vec<PiiOptionError>> {
        let Some(Effective::Single(setting)) = options.options.get("pii") else {
            return Ok(Self::default());
        };
        let Some(table) = setting.value.as_object() else {
            return Ok(Self::default());
        };
        let mut entries = BTreeMap::new();
        let mut errors = Vec::new();
        for (column, value) in table {
            match entry(value) {
                Some(entry) => {
                    entries.insert(column.clone(), entry);
                }
                None => errors.push(PiiOptionError::Malformed {
                    model: options.name.clone(),
                    column: column.clone(),
                }),
            }
        }
        if errors.is_empty() {
            Ok(Self { entries })
        } else {
            Err(errors)
        }
    }

    /// The entries, by column as written, in the order of their names.
    pub fn entries(&self) -> impl Iterator<Item = (&str, PiiEntry)> {
        self.entries
            .iter()
            .map(|(column, entry)| (column.as_str(), *entry))
    }

    /// One [`PiiOptionError::UnknownColumn`] per entry of the model `model` whose column is
    /// not among `columns`, its output columns, letter case aside (MG-REQ-1035.5).
    #[must_use]
    pub fn unknown<'a>(
        &self,
        model: &str,
        columns: impl IntoIterator<Item = &'a String>,
    ) -> Vec<PiiOptionError> {
        let known: BTreeSet<String> = columns.into_iter().map(|c| c.to_lowercase()).collect();
        self.entries
            .keys()
            .filter(|column| !known.contains(&column.to_lowercase()))
            .map(|column| PiiOptionError::UnknownColumn {
                model: model.to_owned(),
                column: column.clone(),
            })
            .collect()
    }
}

/// The entry `value` holds, or `None` when it is malformed.
fn entry(value: &Value) -> Option<PiiEntry> {
    let object = value.as_object()?;
    let reason = object.get("reason").and_then(Value::as_str)?;
    if reason.is_empty()
        || object
            .keys()
            .any(|key| !matches!(key.as_str(), "none" | "allow" | "reason"))
    {
        return None;
    }
    let set = |key: &str| object.get(key).and_then(Value::as_bool) == Some(true);
    match (set("none"), set("allow")) {
        (true, false) => Some(PiiEntry::None),
        (false, true) => Some(PiiEntry::Allow),
        _ => None,
    }
}
