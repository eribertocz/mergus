//! The warnings of reading a project: they never fail the read (MG-REQ-0646.2, MG-REQ-0689).

use mergus_contracts::{Text, Told, displayed, text};

/// A warning about the project. Paths are relative to the project root, separated by `/`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProjectWarning {
    /// A seed has more than 10,000,000 bytes (MG-REQ-0646).
    LargeSeed {
        /// The path of the CSV file.
        path: String,
        /// Its size in bytes.
        bytes: u64,
    },
    /// A model of a schema that is not `gold` nor `intermediate`: no report sees it
    /// (MG-REQ-0389.2).
    Unpublished {
        /// The path of its declaration.
        path: String,
        /// The line of its name.
        line: usize,
        /// Its table.
        name: String,
    },
    /// A `.py` model or a `lib` module calls a Polars method that runs a Python function on
    /// rows or batches (MG-REQ-0689).
    RowFunction {
        /// The path of the file.
        path: String,
        /// The line of the call.
        line: usize,
        /// The column of the call.
        column: usize,
        /// The method, such as `map_elements`.
        method: String,
    },
}

impl ProjectWarning {
    /// Returns the `MG-####` code of the warning (MG-REQ-0646.2).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::LargeSeed { .. } => "MG-0617",
            Self::Unpublished { .. } => "MG-0319",
            Self::RowFunction { .. } => "MG-0646",
        }
    }

    /// Returns the path of the file the warning is about, relative to the project root.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::LargeSeed { path, .. }
            | Self::Unpublished { path, .. }
            | Self::RowFunction { path, .. } => path,
        }
    }

    /// Returns the line the warning is about, when there is one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::LargeSeed { .. } => None,
            Self::Unpublished { line, .. } | Self::RowFunction { line, .. } => Some(*line),
        }
    }

    /// Returns the column the warning is about, when there is one.
    #[must_use]
    pub fn column(&self) -> Option<usize> {
        match self {
            Self::LargeSeed { .. } | Self::Unpublished { .. } => None,
            Self::RowFunction { column, .. } => Some(*column),
        }
    }
}

impl Told for ProjectWarning {
    fn text(&self) -> Text {
        match self {
            Self::LargeSeed { path, bytes } => text!("project-large-seed", path, bytes),
            Self::Unpublished { path, line, name } => {
                text!("project-unpublished", path, line, name)
            }
            Self::RowFunction {
                path,
                line,
                column,
                method,
            } => text!("project-row-function", path, line, column, method),
        }
    }
}

displayed!(ProjectWarning);
