//! The failures of a load of a file table.

use mergus_ports::PortError;
use mergus_source::{FileReadError, ListingError, RenameCase};

use crate::RawError;

/// Why a load of a file table failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FileLoadError {
    /// The files could not be listed (`MG-0414`, MG-REQ-0452).
    #[error(transparent)]
    Listing(#[from] ListingError),
    /// A `rename` target equals an existing raw column but for letter case (`MG-0419`,
    /// MG-REQ-0455.2).
    #[error(transparent)]
    Rename(#[from] RenameCase),
    /// A file could not be read (`MG-0417`, `MG-0418`, MG-REQ-0454).
    #[error(transparent)]
    Read(#[from] FileReadError),
    /// A file changed while it was read (`MG-0416`, MG-REQ-0453.5): nothing of it was kept,
    /// and the next run reads it again.
    #[error(
        "file `{file}` of table `{table}` changed while it was read; nothing of it was \
         loaded, and the next run reads it again"
    )]
    Changed {
        /// The declared table.
        table: String,
        /// The file, relative to the location.
        file: String,
    },
    /// A Parquet column whose type cannot be read into its raw type without loss
    /// (`MG-0405`, MG-REQ-0456.3, MG-REQ-0407).
    #[error(
        "column `{column}` of file `{file}` is {file_type}, which raw column `{column}` of type \
         {raw_type} cannot take without loss"
    )]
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
    #[error(
        "a `[pii]` decision pseudonymizes, and the secret `{{ secret = \"pii_key\" }}` was not resolved; \
         run `mergus secret set pii_key`"
    )]
    NoPiiKey,
    /// A key of `[pii]` names a column a file of the table lacks (`MG-1005`,
    /// MG-REQ-1031.1): the table stops before that file is read; the other tables load.
    #[error(
        "`[pii]` key `{table}.{column}` of source `{source_name}` names column `{column}`, \
         which file `{file}` of table `{table}` does not have"
    )]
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
    #[error(transparent)]
    RequiredColumn(#[from] crate::RequiredColumn),
    /// A file's rows about to be written to raw hold a column that looks personal and has no
    /// decision: INV-07 does not hold (MG-REQ-0146), an internal error that stops the run.
    #[error(transparent)]
    Unclassified(#[from] crate::UnclassifiedPii),
    /// The table is not a table of a `files` source.
    #[error("table `{table}` of source `{source_name}` is not a table of a files source")]
    NotFiles {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
    },
    /// The file system or the database failed.
    #[error(transparent)]
    Port(#[from] PortError),
    /// Raw or the registry could not be written or read.
    #[error(transparent)]
    Raw(#[from] RawError),
    /// The run's cancel token was set between two files: the files committed stay for the
    /// next load to resume (MG-REQ-0418.2).
    #[error("the load was cancelled")]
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
            Self::Port(error) => error.code(),
            Self::NotFiles { .. } | Self::Cancelled => None,
        }
    }
}
