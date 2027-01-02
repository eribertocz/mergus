//! Why the cycle stops before it ends, and the diagnostics of what it found.

use mergus_contracts::names::BINARY;
use mergus_contracts::{Diagnostic, Location, Text, Told, displayed, text};
use mergus_load::InputError;
use mergus_plan::StepFailure;
use mergus_ports::PortError;
use mergus_project::{
    LayoutError, ProjectError, ProjectWarning, UndeclaredEnvironment, closest_table,
};
use mergus_publish::PublishError;
use mergus_security::SecretError;

use crate::{ReadError, RunError};

/// A failure of the cycle that is no problem of the project.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CycleError {
    /// A selection holds a word that is not a selector (MG-REQ-1305).
    InvalidSelector {
        /// The word given.
        given: String,
        /// Why it is not a selector.
        reason: Text,
    },
    /// Something named does not exist in the project (MG-REQ-1305, MG-REQ-1310).
    UnknownName {
        /// What was named: `model`, `source` or `step`.
        kind: &'static str,
        /// The name given.
        given: String,
        /// The closest name that exists, when one is close (MG-REQ-0359).
        closest: Option<String>,
    },
    /// There is no DuckDB, whose extensions need a user cache directory (MG-REQ-0710).
    NoDatabase,
    /// A file or directory of the project cannot be read.
    Unreadable(Text),
    /// A port failed with a code of its own (MG-REQ-0153).
    Port(PortError),
    /// A defect of Mergus.
    Internal(Text),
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
            closest: closest_table(given, names).map(str::to_owned),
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
    pub fn hint(&self) -> Option<Text> {
        match self {
            Self::UnknownName {
                closest: Some(closest),
                ..
            } => Some(text!("cycle-use", closest)),
            _ => None,
        }
    }
}

impl From<UndeclaredEnvironment> for CycleError {
    /// The environment of a command is checked before it starts (MG-REQ-1206.3).
    fn from(error: UndeclaredEnvironment) -> Self {
        Self::Internal(error.text())
    }
}

impl Told for CycleError {
    fn text(&self) -> Text {
        match self {
            Self::InvalidSelector { given, reason } => {
                text!("cycle-invalid-selector", given, reason)
            }
            Self::UnknownName {
                kind,
                given,
                closest,
            } => text!("cycle-unknown-name", kind, given).suggesting(closest.as_deref()),
            Self::NoDatabase => text!("cycle-no-database"),
            Self::Unreadable(detail) => text!("cycle-cycle-unreadable", detail),
            Self::Port(error) => error.text(),
            Self::Internal(detail) => text!("cycle-internal", detail),
        }
    }
}

displayed!(CycleError);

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
            LayoutError::Port(error) => CycleError::Unreadable(error.text()).into(),
            error @ LayoutError::Schema(_) => CycleError::Internal(error.text()).into(),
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
    /// A store that cannot be read or written.
    fn from(failure: StepFailure) -> Self {
        RunError::RawSnapshot(failure).into()
    }
}

impl From<InputError> for Stop {
    fn from(error: InputError) -> Self {
        Self::of_coded(error.code(), error.text())
    }
}

impl Stop {
    /// The failure `message` of another crate: a refusal with its `code`, a defect of Mergus
    /// without one.
    pub(crate) fn of_coded(code: Option<&'static str>, message: Text) -> Self {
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
        hint: project_hint(error.code()),
        rule: error.rule(),
        ..Diagnostic::of_code(error.code(), error.text())
    }
}

/// The hint of a project problem whose catalog `Fix` starts with an example, which would
/// read as if it named the file at fault.
fn project_hint(code: &str) -> Option<Text> {
    match code {
        "MG-0302" => Some(text!("cycle-hint-rename")),
        "MG-0309" => Some(text!("cycle-hint-secret")),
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
        ..Diagnostic::warning_of_code(warning.code(), warning.text())
    }
}

/// The diagnostics of a failed stage 6: one per error of a blocked schema gate
/// (MG-REQ-0232.1), else one with the error's code (MG-REQ-0905).
#[must_use]
pub fn publication_diagnostics(error: &PublishError) -> Vec<Diagnostic> {
    if let PublishError::SchemaGate(errors) = error {
        return errors
            .iter()
            .map(|error| Diagnostic::of_code(error.code, error.text()))
            .collect();
    }
    vec![Diagnostic {
        rule: error.rule().map(str::to_owned),
        ..Diagnostic::of_code(error.code(), error.text())
    }]
}

/// The diagnostic of a secret reference that does not resolve: the fix of a name is
/// `mergus secret set <name>` (MG-REQ-1004.3), the fix of a file that of the catalog.
#[must_use]
pub fn secret_diagnostic(error: &SecretError) -> Diagnostic {
    let found = Diagnostic::of_code(error.code(), error.text());
    let Some(reference) = error.reference() else {
        return found;
    };
    let command = [BINARY, "secret", "set", reference.name()].map(str::to_owned);
    Diagnostic {
        hint: Some(text!("cycle-hint-run", command = command.join(" "))),
        next: vec![command.to_vec()],
        ..found
    }
}

#[cfg(test)]
mod tests {
    use mergus_contracts::{Location, Text};
    use mergus_plan::StepFailure;
    use mergus_project::ProjectWarning;
    use mergus_publish::{PublicationStep, PublishError};
    use mergus_security::{SecretError, SecretRef};

    use super::{publication_diagnostics, secret_diagnostic, warning_diagnostic};

    /// MG-REQ-0600.4: a check that a table does not pass names the rule of Pauta.
    #[test]
    fn mg_req_0600_4_a_check_that_fails_names_its_rule() {
        let failed = |rule: Option<&str>| {
            let error = PublishError::Check {
                step: PublicationStep::Tests,
                failure: StepFailure {
                    rule: rule.map(str::to_owned),
                    name: "gold.orders".to_owned(),
                    code: Some("MG-0660"),
                    message: Text::new("publish-no-base"),
                },
            };
            let mut told = publication_diagnostics(&error);
            assert_eq!(told.len(), 1);
            told.remove(0)
        };
        let told = failed(Some("T207"));
        assert_eq!((told.code, told.rule.as_deref()), ("MG-0660", Some("T207")));
        assert_eq!(failed(None).rule, None);
        let level = PublishError::NoLevel {
            model: "gold.orders".to_owned(),
        };
        assert_eq!(publication_diagnostics(&level)[0].rule, None);
    }

    #[test]
    fn mg_req_0689_a_warning_says_where_it_is() {
        let path = "code/models/rated.py".to_owned();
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
