//! The failures of an incremental load of one table.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;
use mergus_source::{ExtractError, SchemaChange};

use crate::RawError;
use crate::room::NoRoom;

/// Why an incremental load of a table failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// The source could not be read.
    Source(#[from] ExtractError),
    /// Raw or the load registry could not be written or read.
    Raw(#[from] RawError),
    /// What was read could not be kept in the work folder, or read back from it
    /// (MG-REQ-0469.1).
    Parts(PortError),
    /// The disk has no room for what the load would read (`MG-0429`, MG-REQ-0469.5).
    NoRoom(#[from] NoRoom),
    /// The run's cancel token was set between two chunks: the chunks committed stay for the
    /// next load to resume (MG-REQ-0708, MG-REQ-0418.2).
    Cancelled,
    /// A decision of the table pseudonymizes and the run resolved no `pii_key`
    /// (MG-REQ-1033.1). Nothing of the table was read.
    NoPiiKey,
    /// A key of `[pii]` names a column the source table does not have (MG-REQ-1031.1).
    /// Nothing of the table was read; the other tables load.
    MissingPiiColumn {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The column.
        column: String,
    },
    /// A column of the last load is missing from the source (MG-REQ-0407.2).
    SchemaChange(SchemaChange),
    /// A column the table cannot load without looks personal and has no decision
    /// (MG-REQ-0406.6).
    RequiredColumn(#[from] crate::RequiredColumn),
    /// A chunk about to be written to raw holds a column that looks personal and has no
    /// decision: INV-07 does not hold (MG-REQ-0146), an internal error that stops the run.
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
            Self::Parts(error) => error.code(),
            Self::NoRoom(error) => Some(error.code()),
            Self::Cancelled => None,
            Self::NoPiiKey => Some("MG-1003"),
            Self::MissingPiiColumn { .. } => Some("MG-1005"),
            Self::SchemaChange(change) => Some(change.code()),
            Self::RequiredColumn(error) => Some(error.code()),
            Self::Unclassified(error) => Some(error.code()),
        }
    }
}

impl LoadError {
    /// Whether the next load must not go on from what this one read: it read a key twice, or what
    /// it kept cannot be read back. A disk that is full spoils nothing.
    pub(crate) fn spoils_parts(&self) -> bool {
        match self {
            Self::Raw(RawError::RepeatedKey { .. }) => true,
            Self::Parts(error) => !matches!(error, PortError::StorageFull(_)),
            _ => false,
        }
    }
}

impl Told for LoadError {
    fn text(&self) -> Text {
        match self {
            Self::Source(error) => error.text(),
            Self::Raw(error) => error.text(),
            Self::Parts(error) => text!("load-parts", error = error.text::<Text, _>()),
            Self::NoRoom(error) => error.text(),
            Self::Cancelled => text!("load-load-cancelled"),
            Self::NoPiiKey => text!("load-load-no-pii-key"),
            Self::MissingPiiColumn {
                source_name,
                table,
                column,
            } => text!("load-load-missing-pii-column", table, column, source_name),
            Self::SchemaChange(error) => error.text(),
            Self::RequiredColumn(error) => error.text(),
            Self::Unclassified(error) => error.text(),
        }
    }
}

displayed!(LoadError);
