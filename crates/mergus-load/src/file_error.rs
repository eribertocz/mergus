//! The failures of a load of a file table.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;
use mergus_source::{FileReadError, ListingError, RenameCase};

use crate::RawError;
use crate::room::NoRoom;

/// Why a load of a file table failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FileLoadError {
    /// The files could not be listed (`MG-0414`, MG-REQ-0452).
    Listing(#[from] ListingError),
    /// A `rename` target equals an existing raw column but for letter case (`MG-0419`,
    /// MG-REQ-0455.2).
    Rename(#[from] RenameCase),
    /// A file could not be read (`MG-0417`, `MG-0418`, MG-REQ-0454).
    Read(#[from] FileReadError),
    /// A file changed while it was read (`MG-0416`, MG-REQ-0453.5): nothing of it was kept,
    /// and the next run reads it again.
    Changed {
        /// The declared table.
        table: String,
        /// The file, relative to the location.
        file: String,
    },
    /// A Parquet column whose type cannot be read into its raw type without loss
    /// (`MG-0405`, MG-REQ-0456.3, MG-REQ-0407).
    Incompatible {
        /// The file, relative to the location.
        file: String,
        /// The raw column.
        column: String,
        /// The type raw holds.
        raw_type: String,
        /// The type of the file.
        file_type: String,
    },
    /// A decision of the table pseudonymizes and the load has no `pii_key` (`MG-1003`,
    /// MG-REQ-1033.1). No file of the table was read.
    NoPiiKey,
    /// A key of `[pii]` names a column a file of the table lacks (`MG-1005`,
    /// MG-REQ-1031.1): the table stops before that file is read; the other tables load.
    MissingPiiColumn {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The column.
        column: String,
        /// The file, relative to the location.
        file: String,
    },
    /// A column the table cannot load without looks personal and has no decision
    /// (`MG-1009`, MG-REQ-0406.6): the table stops before anything of it is written.
    RequiredColumn(#[from] crate::RequiredColumn),
    /// A file's rows about to be written to raw hold a column that looks personal and has no
    /// decision: INV-07 does not hold (MG-REQ-0146), an internal error that stops the run.
    Unclassified(#[from] crate::UnclassifiedPii),
    /// The table is not a table of a `files` source.
    NotFiles {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
    },
    /// The file system or the database failed.
    Port(#[from] PortError),
    /// Raw or the registry could not be written or read.
    Raw(#[from] RawError),
    /// What was read could not be kept in the work folder, or read back from it
    /// (MG-REQ-0469.1).
    Parts(PortError),
    /// The disk has no room for the files the load would read (`MG-0429`, MG-REQ-0469.5).
    NoRoom(#[from] NoRoom),
    /// The run's cancel token was set between two files: those read stay for the next load to go
    /// on from (MG-REQ-0453.4).
    Cancelled,
}

impl FileLoadError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); that of its port error
    /// for a port failure (MG-REQ-0153), `None` when it has none and for a cancellation.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Listing(error) => error.code(),
            Self::Rename(error) => Some(error.code()),
            Self::Read(error) => error.code(),
            Self::Changed { .. } => Some("MG-0416"),
            Self::Incompatible { .. } => Some("MG-0405"),
            Self::NoPiiKey => Some("MG-1003"),
            Self::MissingPiiColumn { .. } => Some("MG-1005"),
            Self::RequiredColumn(error) => Some(error.code()),
            Self::Unclassified(error) => Some(error.code()),
            Self::Raw(error) => error.code(),
            Self::Port(error) | Self::Parts(error) => error.code(),
            Self::NoRoom(error) => Some(error.code()),
            Self::NotFiles { .. } | Self::Cancelled => None,
        }
    }
}

impl FileLoadError {
    /// Whether the next load must not go on from what this one read: a file gave a key twice, or
    /// what it kept cannot be read back. A disk that is full spoils nothing.
    pub(crate) fn spoils_parts(&self) -> bool {
        match self {
            Self::Raw(RawError::RepeatedKey { .. }) => true,
            Self::Parts(error) => !matches!(error, PortError::StorageFull(_)),
            _ => false,
        }
    }
}

impl Told for FileLoadError {
    fn text(&self) -> Text {
        match self {
            Self::Listing(error) => error.text(),
            Self::Rename(error) => error.text(),
            Self::Read(error) => error.text(),
            Self::Changed { table, file } => text!("load-changed", file, table),
            Self::Incompatible {
                file,
                column,
                raw_type,
                file_type,
            } => text!("load-incompatible", column, file, file_type, raw_type),
            Self::NoPiiKey => text!("load-no-pii-key"),
            Self::MissingPiiColumn {
                source_name,
                table,
                column,
                file,
            } => text!("load-missing-pii-column", table, column, source_name, file),
            Self::RequiredColumn(error) => error.text(),
            Self::Unclassified(error) => error.text(),
            Self::NotFiles { source_name, table } => text!("load-not-files", table, source_name),
            Self::Port(error) => error.text(),
            Self::Raw(error) => error.text(),
            Self::Parts(error) => text!("load-parts", error = error.text::<Text, _>()),
            Self::NoRoom(error) => error.text(),
            Self::Cancelled => text!("load-cancelled"),
        }
    }
}

displayed!(FileLoadError);
