//! The problems of the steps of a model (MG-REQ-0671, MG-REQ-0672, MG-REQ-0676).

use mergus_contracts::{Text, Told, displayed, text};

/// A problem of the steps of a model. Paths are relative to the project root, separated by
/// `/`; lines and columns start at 1, a column counting characters.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StepError {
    /// The model starts with `WITH RECURSIVE` (MG-REQ-0671.3).
    Recursive {
        /// The path of the model.
        path: String,
        /// The line of the `WITH`.
        line: usize,
        /// Its column.
        column: usize,
    },
    /// The model has no step (MG-REQ-0671.4).
    None {
        /// The path of the model.
        path: String,
    },
    /// A step has the name Mergus gives to another position (MG-REQ-0672.3).
    Position {
        /// The path of the model.
        path: String,
        /// The line of the name.
        line: usize,
        /// Its column.
        column: usize,
        /// The position of the step, from 1.
        position: usize,
        /// The name given.
        name: String,
        /// The name of the position.
        expected: String,
    },
    /// The name of a step is not one the user may give (MG-REQ-0672.1).
    Name {
        /// The path of the model.
        path: String,
        /// The line of the name.
        line: usize,
        /// Its column.
        column: usize,
        /// The name given.
        name: String,
        /// Why it is not valid.
        reason: Text,
        /// A valid name.
        expected: String,
    },
    /// Two steps have the same name, compared without case (MG-REQ-0672.3).
    Repeated {
        /// The path of the model.
        path: String,
        /// The line of the later name.
        line: usize,
        /// Its column.
        column: usize,
        /// The name given.
        name: String,
        /// The name Mergus gives to its position.
        expected: String,
    },
    /// A step does not read the step before it (MG-REQ-0676.3).
    SkipsPrevious {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The line where the step starts.
        line: usize,
        /// Its column.
        column: usize,
        /// The name of the step before it.
        expected: String,
    },
    /// A step names itself or a later step (MG-REQ-0676.3).
    NotBefore {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The line of the name it reads.
        line: usize,
        /// Its column.
        column: usize,
        /// The name of the step it reads.
        name: String,
        /// The name of the step before it, unless it is the first.
        expected: Option<String>,
    },
}

impl StepError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Recursive { .. } => "MG-0631",
            Self::None { .. } => "MG-0632",
            Self::Position { .. } => "MG-0633",
            Self::Name { .. } => "MG-0634",
            Self::Repeated { .. } => "MG-0635",
            Self::SkipsPrevious { .. } => "MG-0636",
            Self::NotBefore { .. } => "MG-0638",
        }
    }

    /// Returns the path of the model.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Recursive { path, .. }
            | Self::None { path }
            | Self::Position { path, .. }
            | Self::Name { path, .. }
            | Self::Repeated { path, .. }
            | Self::SkipsPrevious { path, .. }
            | Self::NotBefore { path, .. } => path,
        }
    }

    /// Returns the line and the column of the error; none for a model without steps.
    pub(super) fn at(&self) -> Option<(usize, usize)> {
        match self {
            Self::None { .. } => None,
            Self::Recursive { line, column, .. }
            | Self::Position { line, column, .. }
            | Self::Name { line, column, .. }
            | Self::Repeated { line, column, .. }
            | Self::SkipsPrevious { line, column, .. }
            | Self::NotBefore { line, column, .. } => Some((*line, *column)),
        }
    }
}

impl Told for StepError {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::Recursive { path, line, .. } => text!("project-recursive", path, line),
            Self::None { path } => text!("project-none", path),
            Self::Position {
                path,
                line,
                position,
                name,
                expected,
                ..
            } => text!("project-position", path, line, position, name, expected),
            Self::Name {
                path,
                line,
                name,
                reason,
                expected,
                ..
            } => text!("project-name", path, line, name, reason, expected),
            Self::Repeated {
                path,
                line,
                name,
                expected,
                ..
            } => text!("project-repeated", path, line, name, expected),
            Self::SkipsPrevious {
                path,
                step,
                line,
                expected,
                ..
            } => text!("project-skips-previous", path, line, step, expected),
            Self::NotBefore {
                path,
                step,
                line,
                name,
                expected,
                ..
            } => text!(
                "project-not-before",
                path,
                line,
                step,
                name,
                itself = if step == name { "yes" } else { "no" },
                first = if expected.is_none() { "yes" } else { "no" },
                expected = expected.as_deref().unwrap_or_default()
            ),
        }
    }
}

displayed!(StepError);
