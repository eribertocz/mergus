//! The problems of the parameters of a project (MG-REQ-0693 to MG-REQ-0695).

use super::ProjectError;
use mergus_contracts::{Text, Told, displayed, text};

/// A problem of a parameter. Paths are relative to the project root, separated by `/`; lines
/// and columns start at 1, a column counting characters.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParameterError {
    /// A key or a value of `[parameters]` is not one of a parameter (MG-REQ-0693.1).
    Invalid {
        /// The path of `project.toml`.
        path: String,
        /// The line of the key.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// Why it is not one, and what to write.
        reason: Text,
    },
    /// An environment gives a value to a parameter that `[parameters]` does not declare
    /// (MG-REQ-0693.2).
    Undeclared {
        /// The path of `project.toml`.
        path: String,
        /// The line of the key.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// The environment.
        environment: String,
        /// The name given.
        name: String,
        /// The type of the value given.
        given: String,
        /// The closest declared parameter.
        suggestion: Option<String>,
    },
    /// An environment gives a parameter a value of another type (MG-REQ-0693.2).
    OtherType {
        /// The path of `project.toml`.
        path: String,
        /// The line of the key.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// The environment.
        environment: String,
        /// The parameter.
        name: String,
        /// The type `[parameters]` gives it.
        declared: String,
        /// The type of the value given.
        given: String,
    },
    /// An object of the project is named like a parameter (MG-REQ-0693.3).
    NameTaken {
        /// The path of the file that gives the object its name.
        path: String,
        /// The line of the name, when the file writes it.
        line: Option<usize>,
        /// What the object is: `model`, `raw table`, `seed`, `step` or `macro`.
        object: &'static str,
        /// The name of both.
        name: String,
        /// Whether the parameter is one of a run.
        of_run: bool,
    },
    /// A step names a parameter it may not use (MG-REQ-0694.1, MG-REQ-0695.3).
    Unknown {
        /// The path of the model.
        path: String,
        /// The step.
        step: String,
        /// The line of the parameter.
        line: usize,
        /// Its column.
        column: usize,
        /// The name as the step writes it: with its `$` in SQL.
        name: String,
        /// Whether it is the start or the end of the period.
        of_period: bool,
        /// The closest name the step may use, written the same way.
        suggestion: Option<String>,
        /// Every name the step may use, written the same way.
        usable: Vec<String>,
    },
    /// The annotation of an argument of a step does not fit what the argument receives
    /// (MG-REQ-0695.2).
    Annotation {
        /// The path of the model.
        path: String,
        /// The step.
        step: String,
        /// The argument.
        argument: String,
        /// The line of the argument.
        line: usize,
        /// Its column.
        column: usize,
        /// The annotation.
        annotation: String,
        /// The Python type of what the argument receives.
        received: String,
    },
}

/// `names` as a message lists them.
fn listed(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    names.join(", ")
}

impl ParameterError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => "MG-0650",
            Self::Undeclared { .. } => "MG-0651",
            Self::OtherType { .. } => "MG-0652",
            Self::NameTaken { .. } => "MG-0653",
            Self::Unknown { .. } => "MG-0654",
            Self::Annotation { .. } => "MG-0655",
        }
    }

    /// Returns the path of the file that causes the error.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Invalid { path, .. }
            | Self::Undeclared { path, .. }
            | Self::OtherType { path, .. }
            | Self::NameTaken { path, .. }
            | Self::Unknown { path, .. }
            | Self::Annotation { path, .. } => path,
        }
    }

    /// Returns the line that causes the error, when there is one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Invalid { line, .. }
            | Self::Undeclared { line, .. }
            | Self::OtherType { line, .. }
            | Self::Unknown { line, .. }
            | Self::Annotation { line, .. } => Some(*line),
            Self::NameTaken { line, .. } => *line,
        }
    }

    /// Returns the column that causes the error, when there is one.
    #[must_use]
    pub fn column(&self) -> Option<usize> {
        match self {
            Self::Unknown { column, .. } | Self::Annotation { column, .. } => Some(*column),
            _ => None,
        }
    }

    /// Returns the configuration key that causes the error, dotted from the root of its file.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::Invalid { key, .. }
            | Self::Undeclared { key, .. }
            | Self::OtherType { key, .. } => Some(key),
            _ => None,
        }
    }
}

impl Told for ParameterError {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::Invalid {
                path,
                line,
                key,
                reason,
            } => text!("project-parameter-invalid", path, line, key, reason),
            Self::Undeclared {
                path,
                line,
                key,
                environment,
                name,
                given,
                suggestion,
            } => text!(
                "project-undeclared",
                path,
                line,
                key,
                environment,
                name,
                given
            )
            .suggesting(suggestion.as_deref()),
            Self::OtherType {
                path,
                line,
                key,
                environment,
                name,
                declared,
                given,
            } => text!(
                "project-parameter-other-type",
                path,
                line,
                key,
                environment,
                given,
                name,
                declared
            ),
            Self::NameTaken {
                path,
                line,
                object,
                name,
                of_run,
            } => text!(
                "project-name-taken",
                path,
                located = if line.is_some() { "yes" } else { "no" },
                line = line.unwrap_or_default(),
                object,
                name,
                like = if *of_run { "run" } else { "project" }
            ),
            Self::Unknown {
                path,
                step,
                line,
                column,
                name,
                of_period,
                suggestion,
                usable,
            } => text!(
                "project-parameter-unknown",
                path,
                line,
                column,
                step,
                name,
                period = if *of_period { "yes" } else { "no" },
                usable = listed(usable)
            )
            .suggesting(suggestion.as_deref()),
            Self::Annotation {
                path,
                step,
                argument,
                line,
                column,
                annotation,
                received,
            } => text!(
                "project-annotation",
                path,
                line,
                column,
                argument,
                step,
                annotation,
                received
            ),
        }
    }
}

displayed!(ParameterError);

impl From<ParameterError> for ProjectError {
    fn from(error: ParameterError) -> Self {
        Self::Parameter(Box::new(error))
    }
}
