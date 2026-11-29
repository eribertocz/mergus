//! The `checks` of a model, from its effective options (MG-REQ-0333).

use mergus_ports::PortError;
use mergus_project::{Effective, ModelOptions, Origin};
use serde_json::Value;

use crate::{Check, CheckContext, CheckError, LocatedError, parse_check};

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

/// Why the `checks` of a model cannot be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// The SQL parser cannot be reached.
    #[error(transparent)]
    Port(#[from] PortError),
    /// Some entries are invalid: every error, in the order of the entries.
    #[error("{} invalid checks", .0.len())]
    Invalid(Vec<LocatedError>),
}

/// Parses every `checks` entry of `model`, in the order of its effective option.
///
/// # Errors
///
/// Fails with [`ReadError::Port`] when the parser cannot be reached, and with
/// [`ReadError::Invalid`] holding the error of every entry that is not valid.
pub fn read_checks(
    model: &ModelOptions,
    context: &CheckContext<'_>,
) -> Result<Vec<CheckEntry>, ReadError> {
    let settings = match model.options.get("checks") {
        Some(Effective::List(settings)) => settings.as_slice(),
        Some(Effective::Single(setting)) => std::slice::from_ref(setting),
        None => &[],
    };
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for setting in settings {
        let parsed = match &setting.value {
            Value::String(text) => parse_check(text, context)?,
            other => Err(CheckError::Malformed {
                entry: other.to_string(),
                reason: "the entry is not a string".to_owned(),
                expected: "[block|warn] <test>(<arguments>)",
                closest: None,
            }),
        };
        let origin = setting.origin.clone();
        match parsed {
            Ok(check) => entries.push(CheckEntry {
                text: setting.value.as_str().unwrap_or_default().to_owned(),
                check,
                origin,
            }),
            Err(error) => errors.push(LocatedError { origin, error }),
        }
    }
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(ReadError::Invalid(errors))
    }
}
