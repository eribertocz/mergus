//! Why the cycle stops before it ends, and the diagnostics of what it found.

use mergus_contracts::names::BINARY;
use mergus_contracts::{Diagnostic, Location};
use mergus_load::InputError;
use mergus_plan::StepFailure;
use mergus_ports::PortError;
use mergus_project::{
    LayoutError, ProjectError, ProjectWarning, UndeclaredEnvironment, closest_name,
};
use mergus_publish::PublishError;
use mergus_security::SecretError;

use crate::{ReadError, RunError};

/// A failure of the cycle that is no problem of the project.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CycleError {
    /// A selection holds a word that is not a selector (MG-REQ-1305).
    #[error("`{given}` is not a selector: {reason}")]
    InvalidSelector {
        /// The word given.
        given: String,
        /// Why it is not a selector.
        reason: &'static str,
    },
    /// Something named does not exist in the project (MG-REQ-1305, MG-REQ-1310).
    #[error("{kind} `{given}` does not exist{}", did_you_mean(.closest.as_deref()))]
    UnknownName {
        /// What was named: `model`, `source` or `step`.
        kind: &'static str,
        /// The name given.
        given: String,
        /// The closest name that exists, when one is close (MG-REQ-0359).
        closest: Option<String>,
    },
    /// There is no DuckDB, whose extensions need a user cache directory (MG-REQ-0710).
    #[error("no DuckDB is available: there is no user cache directory for its extensions")]
    NoDatabase,
    /// A file or directory of the project cannot be read.
    #[error("the project cannot be read: {0}")]
    Unreadable(String),
    /// A port failed with a code of its own (MG-REQ-0153).
    #[error(transparent)]
    Port(PortError),
    /// A defect of Mergus.
    #[error("internal error: {0}")]
    Internal(String),
}

impl CycleError {
    /// The `kind` named `given`, which is none of `names`.
    #[must_use]
    pub fn unknown<'n>(
        kind: &'static str,
        given: &str,
        names: impl Iterator<Item = &'n str>,
    ) -> Self {
        Self::UnknownName {
            kind,
            given: given.to_owned(),
            closest: closest_name(given, names).map(str::to_owned),
        }
    }

    /// Its `MG-####` code (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidSelector { .. } => "MG-1309",
            Self::UnknownName { .. } => "MG-1310",
            Self::NoDatabase => "MG-0707",
            Self::Unreadable(_) => "MG-1303",
            Self::Port(error) => error.code().unwrap_or("MG-1304"),
            Self::Internal(_) => "MG-1304",
        }
    }

    /// What to do, when it is more precise than the catalog of errors.
    #[must_use]
    pub fn hint(&self) -> Option<String> {
        match self {
            Self::UnknownName {
                closest: Some(closest),
                ..
            } => Some(format!("Use `{closest}`.")),
            _ => None,
        }
    }
}

/// `; did you mean ...?` when there is a `closest` name (MG-REQ-0359).
fn did_you_mean(closest: Option<&str>) -> String {
    closest.map_or_else(String::new, |closest| {
        format!("; did you mean `{closest}`?")
    })
}

impl From<UndeclaredEnvironment> for CycleError {
    /// The environment of a command is checked before it starts (MG-REQ-1206.3).
    fn from(error: UndeclaredEnvironment) -> Self {
        Self::Internal(error.to_string())
    }
}

/// Why a part of the cycle gives nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Its cancel token was set (MG-REQ-0710.2).
    Cancelled,
    /// The project, or what the command asks of it, has these problems.
    Refused(Vec<Diagnostic>),
    /// It cannot work.
    Failed(CycleError),
}

impl From<CycleError> for Stop {
    fn from(error: CycleError) -> Self {
        Self::Failed(error)
    }
}

impl From<Diagnostic> for Stop {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Refused(vec![diagnostic])
    }
}

impl From<Vec<Diagnostic>> for Stop {
    fn from(diagnostics: Vec<Diagnostic>) -> Self {
        Self::Refused(diagnostics)
    }
}

impl From<LayoutError> for Stop {
    fn from(error: LayoutError) -> Self {
        match error {
            LayoutError::Invalid(errors) => {
                Self::Refused(errors.iter().map(project_diagnostic).collect())
            }
            LayoutError::Port(error) => CycleError::Unreadable(error.to_string()).into(),
            error @ LayoutError::Schema(_) => CycleError::Internal(error.to_string()).into(),
        }
    }
}

impl From<ReadError> for Stop {
    /// Every problem of the project, of every file.
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Invalid(files) => {
                let errors = files.iter().flat_map(|file| &file.errors);
                Self::Refused(errors.map(project_diagnostic).collect())
            }
            ReadError::Unreadable(error) => error.into(),
        }
    }
}

impl From<RunError> for Stop {
    fn from(error: RunError) -> Self {
        error.diagnostic().map_or_else(Self::Failed, Self::from)
    }
}

impl From<StepFailure> for Stop {
    /// A raw store that cannot be read or written.
    fn from(failure: StepFailure) -> Self {
        RunError::RawSnapshot(failure).into()
    }
}

impl From<InputError> for Stop {
    fn from(error: InputError) -> Self {
        Self::of_coded(error.code(), error.to_string())
    }
}

impl Stop {
    /// The failure `message` of another crate: a refusal with its `code`, a defect of Mergus
    /// without one.
    pub(crate) fn of_coded(code: Option<&'static str>, message: String) -> Self {
        match code {
            Some(code) => Diagnostic::of_code(code, message).into(),
            None => CycleError::Internal(message).into(),
        }
    }
}

/// The diagnostic of a problem of the project, located at its file and, when the problem names
/// them, its line and its column (MG-REQ-1346.2).
#[must_use]
pub fn project_diagnostic(error: &ProjectError) -> Diagnostic {
    Diagnostic {
        location: Some(Location {
            column: error.column(),
            ..Location::at(error.path(), error.line())
        }),
        hint: project_hint(error.code()).map(str::to_owned),
        ..Diagnostic::of_code(error.code(), error.to_string())
    }
}

/// The hint of a project problem whose catalog `Fix` starts with an example, which would
/// read as if it named the file at fault.
fn project_hint(code: &str) -> Option<&'static str> {
    match code {
        "MG-0301" => Some("Rename one of the two files so that every model name is unique."),
        "MG-0302" => Some("Rename it to the valid name the message suggests."),
        "MG-0309" => Some(
            "Store the value in a secret backend and reference it as \
                 `{ secret = \"<name>\" }`.",
        ),
        _ => None,
    }
}

/// The warning `warning` of the project, located at its file and, when it names one, its line
/// (MG-REQ-0689).
#[must_use]
pub fn warning_diagnostic(warning: &ProjectWarning) -> Diagnostic {
    Diagnostic {
        location: Some(Location {
            column: warning.column(),
            ..Location::at(warning.path(), warning.line())
        }),
        ..Diagnostic::warning_of_code(warning.code(), warning.to_string())
    }
}

/// The diagnostics of a failed stage 6: one per error of a blocked schema gate
/// (MG-REQ-0232.1), else one with the error's code (MG-REQ-0905).
#[must_use]
pub fn publication_diagnostics(error: &PublishError) -> Vec<Diagnostic> {
    if let PublishError::SchemaGate(errors) = error {
        return errors
            .iter()
            .map(|error| Diagnostic::of_code(error.code, error.to_string()))
            .collect();
    }
    vec![Diagnostic::of_code(error.code(), error.to_string())]
}

/// The diagnostic of a secret reference that does not resolve: the fix of a name is
/// `mergus secret set <name>` (MG-REQ-1004.3), the fix of a file that of the catalog.
#[must_use]
pub fn secret_diagnostic(error: &SecretError) -> Diagnostic {
    let found = Diagnostic::of_code(error.code(), error.to_string());
    let Some(reference) = error.reference() else {
        return found;
    };
    let command = [BINARY, "secret", "set", reference.name()].map(str::to_owned);
    Diagnostic {
        hint: Some(format!("Run `{}`.", command.join(" "))),
        next: vec![command.to_vec()],
        ..found
    }
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Location;
    use mergus_project::ProjectWarning;
    use mergus_security::{SecretError, SecretRef};

    use super::{secret_diagnostic, warning_diagnostic};

    #[test]
    fn mg_req_0689_a_warning_says_where_it_is() {
        let path = "models/rated.py".to_owned();
        let warning = warning_diagnostic(&ProjectWarning::RowFunction {
            path: path.clone(),
            line: 3,
            column: 9,
            method: "map_elements".to_owned(),
        });
        assert!(warning.warning);
        let place = Location {
            file: path,
            line: Some(3),
            column: Some(9),
        };
        assert_eq!(warning.location, Some(place));
    }

    #[test]
    fn mg_req_1004_3_a_secret_that_is_not_found_says_how_to_set_it() {
        let found = secret_diagnostic(&SecretError::NotFound {
            reference: SecretRef::from_name("till").unwrap(),
            keychain: None,
        });
        assert_eq!(found.hint.unwrap(), "Run `mergus secret set till`.");
        assert_eq!(found.next, [["mergus", "secret", "set", "till"]]);

        let file = secret_diagnostic(&SecretError::File {
            key: "gold.catalog".to_owned(),
            path: "key".to_owned(),
            problem: mergus_contracts::Text::new("security-file-empty"),
        });
        assert_eq!((file.code, file.hint), ("MG-1018", None));
    }
}
