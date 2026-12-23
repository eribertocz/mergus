//! The failures of a segment.

use mergus_ports::{PortError, RefusedAccess};

/// Why a segment did not run to its end.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EngineError {
    /// A value, or a column, of an input or of the output cannot be represented exactly in
    /// the type its schema declares: a DECIMAL overflow, a HUGEINT beyond BIGINT, a lost
    /// digit, a changed time zone, a Parquet column of another type, or an Arrow type DuckDB
    /// has no exact type for (MG-REQ-0180). Nothing was rounded, truncated or cast, and no
    /// output was written.
    #[error("table `{table}`, column `{column}`: {reason}")]
    Unrepresentable {
        /// The input, as the segment's SQL names it, or the output.
        table: String,
        /// The column.
        column: String,
        /// What cannot be represented, and in which type.
        reason: String,
    },
    /// The DuckDB session has the `icu` extension loaded. With it, DuckDB gives a
    /// `TIMESTAMPTZ` back in the session's time zone, which can be the host's, so zoned
    /// timestamps would depend on the machine (MG-REQ-0180). The step failed before it ran.
    #[error(
        "the DuckDB session has the `icu` extension loaded, so time zones would depend on the host"
    )]
    ZoneExtensionLoaded,
    /// DuckDB rejected the step's SQL when the segment ran it: a parser, catalog or binder
    /// error in its text (MG-REQ-0710.2), or an error while it computed the rows
    /// (MG-REQ-0134.1). No output was written.
    #[error("model `{model}`: DuckDB rejected its SQL: {message}")]
    Sql {
        /// The model, the name of the segment's output.
        model: String,
        /// DuckDB's message.
        message: String,
    },
    /// The locked session of the segment refused a text of the project: a macro, or the
    /// step's SQL, asked for a file, a URL, an attach, an install, a load or a setting
    /// (MG-REQ-0134.1). DuckDB's text, which can quote a path or a URL, is not carried. No
    /// output was written; the run ends with exit code 6.
    #[error("model `{model}`: a project text was refused by the locked run session: {access}")]
    Locked {
        /// The model, the name of the segment's output.
        model: String,
        /// The kind of access refused.
        access: RefusedAccess,
    },
    /// A boundary file cannot be written or read as Arrow IPC.
    #[error("the boundary `{path}` is not a readable Arrow IPC file: {source}")]
    Boundary {
        /// The file, in the run's work directory.
        path: String,
        /// What went wrong, with its kind (MG-REQ-0153).
        source: PortError,
    },
    /// A scratch database of a Parquet output, its write-ahead log or its spill directory
    /// exists and cannot be removed, for example because another process holds it.
    #[error("the scratch database `{path}` cannot be removed: {source}")]
    Scratch {
        /// The file or directory.
        path: String,
        /// What the file system reported.
        source: PortError,
    },
    /// A value of a table cannot be displayed for its hash (MG-REQ-0638).
    #[error("a value cannot be displayed for the table hash: {reason}")]
    Hash {
        /// What went wrong.
        reason: String,
    },
    /// A full rebuild would drop or rewrite the history table `table`, and the command does
    /// not carry `--rebuild-history` with its confirmation (MG-REQ-0665). The table is kept.
    #[error(
        "the history table `{table}` is not rebuilt without `--rebuild-history` and a confirmation"
    )]
    HistoryRebuild {
        /// The history table.
        table: String,
    },
    /// The input of the history table `table` is not a changes view and has `count` values
    /// of its key column `column` more than once, so its rows have no order to be applied in
    /// (MG-REQ-0662). The history table is unchanged. The values themselves are row data and
    /// are never carried (MG-REQ-1103).
    #[error(
        "the input of the history table `{table}` has {count} {} of the key `{column}` more than once",
        if *count == 1 { "value" } else { "values" }
    )]
    HistoryRepeatedKey {
        /// The history table.
        table: String,
        /// The key column.
        column: String,
        /// How many key values occur more than once.
        count: u64,
    },
    /// The `by = "<column>"` column `column` of the input of the history table `table` has
    /// the DuckDB type `data_type`, not `DATE`, `TIMESTAMP` or `TIMESTAMPTZ`, so its value
    /// cannot be a version's `_valid_from` (MG-REQ-0663.6). Nothing was written.
    #[error(
        "the `by` column `{column}` of the history table `{table}` is `{data_type}`, not DATE, TIMESTAMP or TIMESTAMPTZ"
    )]
    HistoryByType {
        /// The history table.
        table: String,
        /// The `by` column.
        column: String,
        /// Its DuckDB type, as `DESCRIBE` writes it.
        data_type: String,
    },
    /// A row the run of the history table `table` reads has a NULL in its key column `key`,
    /// so it matches no version (MG-REQ-0663.8). Nothing was written.
    #[error("the input of the history table `{table}` has a NULL in its key column `{key}`")]
    HistoryNullKey {
        /// The history table.
        table: String,
        /// The key column.
        key: String,
    },
    /// The DuckDB file of a source the segment reads in place cannot be attached read-only
    /// (MG-REQ-0517.1). The caller reports it with the code attaching the file at extraction
    /// reports.
    #[error("source {name} cannot be attached read-only: {reason}")]
    DuckDbFileNotAttached {
        /// The source, as its errors name it.
        name: String,
        /// The kind of the failure, never DuckDB's text.
        reason: String,
    },
    /// A PostgreSQL source the segment reads in place cannot be attached read-only
    /// (MG-REQ-0517.1). The caller reports it with the code attaching the source at
    /// extraction reports.
    #[error("source {name} cannot be attached read-only: {reason}")]
    PostgresNotAttached {
        /// The source and the reference of its secret, never the secret's value.
        name: String,
        /// The kind of the failure, never DuckDB's text, which can hold its connection.
        reason: String,
    },
    /// A catalog the segment reads cannot be attached read-only.
    #[error("{name} cannot be attached read-only: the database cannot attach it: {reason}")]
    CatalogNotAttached {
        /// The catalog, by its alias.
        name: String,
        /// The kind of the failure, never DuckDB's text, which can hold its connection.
        reason: String,
        /// The code of that kind (MG-REQ-0153); `None` when it is of none.
        code: Option<&'static str>,
    },
    /// A history run failed with `error`, and its `ROLLBACK` failed too with `rollback`.
    #[error("{error}; the rollback failed too: {rollback}")]
    RolledBack {
        /// Why the run failed.
        error: Box<EngineError>,
        /// Why the rollback failed.
        rollback: PortError,
    },
    /// The run's cancel token was set: the segment stopped before its session opened, at
    /// the next batch it streamed, or when DuckDB interrupted the statement it ran, and left
    /// no output file (MG-REQ-0708). The run ends with exit code 7.
    #[error("the segment was cancelled")]
    Cancelled,
    /// DuckDB or the file system failed.
    #[error(transparent)]
    Port(PortError),
}

impl From<PortError> for EngineError {
    /// A statement DuckDB interrupted for the cancel token is [`EngineError::Cancelled`];
    /// any other failure is [`EngineError::Port`].
    fn from(error: PortError) -> Self {
        match error {
            PortError::Cancelled => Self::Cancelled,
            error => Self::Port(error),
        }
    }
}

impl EngineError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008), that of its port error for a
    /// port failure (MG-REQ-0153); `None` for a port failure of no known kind, for a source
    /// read in place that cannot be attached, which the caller reports with the code of its
    /// extraction, and for a cancellation, which is not a failure.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Unrepresentable { .. } => Some("MG-0101"),
            Self::ZoneExtensionLoaded => Some("MG-0102"),
            Self::Sql { .. } => Some("MG-0708"),
            Self::Locked { .. } => Some("MG-0103"),
            Self::HistoryRebuild { .. } => Some("MG-0607"),
            Self::HistoryRepeatedKey { .. } => Some("MG-0608"),
            Self::HistoryByType { .. } => Some("MG-0609"),
            Self::HistoryNullKey { .. } => Some("MG-0610"),
            Self::RolledBack { error, .. } => error.code(),
            Self::Boundary { source, .. } | Self::Scratch { source, .. } | Self::Port(source) => {
                source.code()
            }
            Self::CatalogNotAttached { code, .. } => *code,
            Self::Hash { .. }
            | Self::DuckDbFileNotAttached { .. }
            | Self::PostgresNotAttached { .. }
            | Self::Cancelled => None,
        }
    }
}

/// The failure `error` of a statement that runs the step's SQL: [`EngineError::Sql`] for
/// `model` when DuckDB refuses its text or fails to compute its rows (MG-REQ-0710.2,
/// MG-REQ-0134.1), else `error`.
pub(crate) fn rejected(model: &str, error: EngineError) -> EngineError {
    match error {
        EngineError::Port(PortError::Refused(message) | PortError::Failed(message)) => {
            EngineError::Sql {
                model: model.to_owned(),
                message,
            }
        }
        other => other,
    }
}

/// The failure `error` of a locked session: an access it refused to a text of the project is
/// [`EngineError::Locked`] for `model` (MG-REQ-0134.1), else `error`.
pub(crate) fn refused(model: &str, error: EngineError) -> EngineError {
    match error {
        EngineError::Port(PortError::LockRefused { access }) => EngineError::Locked {
            model: model.to_owned(),
            access,
        },
        other => other,
    }
}
