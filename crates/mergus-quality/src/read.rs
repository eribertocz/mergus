//! The `checks` of a model, from its effective options (MG-REQ-0333).

use mergus_project::{Effective, ModelOptions, Origin};
use serde_json::Value;

use crate::{Check, CheckError, LocatedError, parse_check};

/// One parsed `checks` entry and where it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckEntry {
    /// The entry, as written.
    pub text: String,
    /// The parsed check.
    pub check: Check,
    /// Where it is written.
    pub origin: Origin,
}

/// Parses every `checks` entry of `model`, in the order of its effective option.
///
/// # Errors
///
/// Fails with the error of every entry that does not parse, in the same order.
pub fn read_checks(model: &ModelOptions) -> Result<Vec<CheckEntry>, Vec<LocatedError>> {
    let settings = match model.options.get("checks") {
        Some(Effective::List(settings)) => settings.as_slice(),
        Some(Effective::Single(setting)) => std::slice::from_ref(setting),
        None => &[],
    };
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for setting in settings {
        let text = match &setting.value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let parsed = match &setting.value {
            Value::String(text) => parse_check(text),
            _ => Err(CheckError::Malformed {
                entry: text.clone(),
                expected: "[block|warn] <test>(<arguments>)",
                closest: None,
            }),
        };
        match parsed {
            Ok(check) => entries.push(CheckEntry {
                text,
                check,
                origin: setting.origin.clone(),
            }),
            Err(error) => errors.push(LocatedError {
                origin: setting.origin.clone(),
                error,
            }),
        }
    }
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(errors)
    }
}
