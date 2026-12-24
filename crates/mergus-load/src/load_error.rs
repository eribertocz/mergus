//! The failures of an incremental load of one table.

use mergus_source::{ExtractError, SchemaChange};

use crate::RawError;

/// Why an incremental load of a table failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// The source could not be read.
    #[error(transparent)]
    Source(#[from] ExtractError),
    /// Raw or the load registry could not be written or read.
    #[error(transparent)]
    Raw(#[from] RawError),
    /// The run's cancel token was set between two chunks: the chunks committed stay for the
    /// next load to resume (MG-REQ-0708, MG-REQ-0418.2).
    #[error("the load was cancelled")]
    Cancelled,
    /// A decision of the table pseudonymizes and the run resolved no `pii_key`
    /// (MG-REQ-1033.1). Nothing of the table was read.
    #[error(
        "a `[pii]` decision pseudonymizes, and the secret `{{ secret = \"pii_key\" }}` was not resolved; \
         run `mergus secret set pii_key`"
    )]
    NoPiiKey,
    /// A key of `[pii]` names a column the source table does not have (MG-REQ-1031.1).
    /// Nothing of the table was read; the other tables load.
    #[error(
        "`[pii]` key `{table}.{column}` of source `{source_name}` names column `{column}`, \
         which table `{table}` does not have in the source"
    )]
    MissingPiiColumn {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The column.
        column: String,
    },
    /// A column of the last load is missing from the source (MG-REQ-0407.2).
    #[error(transparent)]
    SchemaChange(SchemaChange),
    /// A column the table cannot load without looks personal and has no decision
    /// (MG-REQ-0406.6).
    #[error(transparent)]
    RequiredColumn(#[from] crate::RequiredColumn),
    /// A chunk about to be written to raw holds a column that looks personal and has no
    /// decision: INV-07 does not hold (MG-REQ-0146), an internal error that stops the run.
    #[error(transparent)]
    Unclassified(#[from] crate::UnclassifiedPii),
}

impl LoadError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); `None` for a port failure of
    /// the source or a failure of the load registry.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Source(error) => error.code(),
            Self::Raw(error) => error.code(),
            Self::Cancelled => None,
            Self::NoPiiKey => Some("MG-1003"),
            Self::MissingPiiColumn { .. } => Some("MG-1005"),
            Self::SchemaChange(change) => Some(change.code()),
            Self::RequiredColumn(error) => Some(error.code()),
            Self::Unclassified(error) => Some(error.code()),
        }
    }
}
