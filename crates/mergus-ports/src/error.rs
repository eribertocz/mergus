//! The error every port returns.

use std::path::PathBuf;
use std::time::Duration;

use crate::RefusedAccess;

/// A failure reported by a port.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    /// The file, object, source, host or program does not exist.
    #[error("`{0}` was not found")]
    NotFound(String),
    /// The operation failed.
    #[error("{0}")]
    Failed(String),
    /// A conditional write was refused, and nothing was written: the file or object already
    /// exists, or it changed since it was read.
    #[error("`{0}` already exists or changed since it was read")]
    Conflict(String),
    /// DuckDB refused a statement: a parser, catalog or binder error in its text, which the
    /// user can fix. The message is DuckDB's.
    #[error("{0}")]
    Refused(String),
    /// A column type that is not a DuckDB scalar type Mergus writes into DDL.
    #[error("`{0}` is not a DuckDB column type Mergus can create")]
    UnsupportedType(String),
    /// A DuckDB extension is not in its cache directory and cannot be downloaded from its
    /// host (MG-REQ-0194.3).
    #[error(
        "the DuckDB extension `{extension}` is not in `{}` and cannot be downloaded from `{host}`",
        cache_dir.display()
    )]
    ExtensionUnavailable {
        /// The name of the extension.
        extension: String,
        /// The host it is downloaded from.
        host: String,
        /// The directory it is cached in.
        cache_dir: PathBuf,
    },
    /// A cached DuckDB extension whose signature DuckDB rejects (MG-REQ-1058.1). It is never
    /// loaded unsigned.
    #[error(
        "the DuckDB extension `{extension}` in `{}` failed DuckDB's signature check: {detail}; \
         delete its cached file so that it is downloaded again",
        cache_dir.display()
    )]
    ExtensionRejected {
        /// The name of the extension.
        extension: String,
        /// The directory it is cached in.
        cache_dir: PathBuf,
        /// DuckDB's own text.
        detail: String,
    },
    /// A PostgreSQL connection that is not local sets an `sslmode` that does not verify the
    /// server (MG-REQ-1052.1). It is refused before connecting.
    #[error(
        "the PostgreSQL connection `{connection}` sets `sslmode={sslmode}`, which does not \
         verify the server's certificate and host name; only a local connection may, so use \
         `sslmode=verify-full`"
    )]
    UnverifiedTls {
        /// The connection, without its password (MG-REQ-1002).
        connection: String,
        /// The `sslmode` it sets.
        sslmode: String,
    },
    /// A DuckLake catalog attached with the `ENCRYPTED` option exists and is not encrypted
    /// (MG-REQ-0515.3).
    #[error("the DuckLake catalog `{catalog}` is not encrypted")]
    UnencryptedCatalog {
        /// The metadata database of the catalog, as attached.
        catalog: String,
    },
    /// The connection value of a PostgreSQL source already sets a libpq parameter that
    /// Mergus sets for a protected session (MG-REQ-0429.3). The value is never shown.
    #[error(
        "the connection value of source `{source_name}` already sets `{parameter}`, which Mergus \
         sets for every source session"
    )]
    SessionParameterSet {
        /// The name the source is attached as.
        source_name: String,
        /// The parameter, `application_name` or `options`.
        parameter: String,
    },
    /// No Python interpreter was found: neither the configured one, nor one in the project's
    /// `.venv`, nor one on the search path. `searched` lists what was tried, in order.
    #[error("no Python interpreter was found; tried {}", .searched.join(", "))]
    PythonNotFound {
        /// The interpreters tried, in order.
        searched: Vec<String>,
    },
    /// A program did not finish in time and was killed.
    #[error("`{program}` did not finish within {after:?} and was stopped")]
    TimedOut {
        /// The program.
        program: String,
        /// The limit it reached.
        after: Duration,
    },
    /// A Python file is not valid Python. The message is the interpreter's; lines and columns
    /// start at 1, and a column counts characters.
    #[error("{message}")]
    PythonSyntax {
        /// The interpreter's message.
        message: String,
        /// The line of the error, when the interpreter gives one.
        line: Option<u32>,
        /// The column of the error, when the interpreter gives one.
        column: Option<u32>,
    },
    /// This machine cannot confine the Python child of a Polars model, so none was started
    /// (MG-REQ-0688.5).
    #[error("{0}")]
    Unconfined(String),
    /// The run's cancel token was set while the operation ran: DuckDB interrupted the
    /// statement, which wrote nothing more (MG-REQ-0708.1). It is not a failure.
    #[error("the operation was cancelled")]
    Cancelled,
    /// A session locked for project text refused a statement (MG-REQ-0134.1): DuckDB gave a
    /// Permission Error, or an Invalid Input Error ending with "the configuration has been
    /// locked". DuckDB's text, which can quote a path or a URL, is not kept.
    #[error("the locked session refused the statement: {access}")]
    LockRefused {
        /// The kind of access refused.
        access: RefusedAccess,
    },
}

impl PortError {
    /// Returns the `MG-####` code of an error the user can fix in the project
    /// (MG-REQ-0008); `None` for the others, which the caller reports with its own code.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::SessionParameterSet { .. } => Some("MG-0410"),
            Self::UnverifiedTls { .. } => Some("MG-1013"),
            Self::ExtensionRejected { .. } => Some("MG-1014"),
            Self::LockRefused { .. } => Some("MG-0103"),
            Self::Unconfined(_) => Some("MG-0649"),
            Self::NotFound(_)
            | Self::Failed(_)
            | Self::Conflict(_)
            | Self::Refused(_)
            | Self::UnsupportedType(_)
            | Self::ExtensionUnavailable { .. }
            | Self::UnencryptedCatalog { .. }
            | Self::PythonNotFound { .. }
            | Self::TimedOut { .. }
            | Self::PythonSyntax { .. }
            | Self::Cancelled => None,
        }
    }
}
