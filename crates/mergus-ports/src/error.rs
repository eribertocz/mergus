//! The error every port returns.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{Cause, Message, Place, RefusedAccess, message};

/// A failure reported by a port. A failure of a known kind carries it (MG-REQ-0153), and
/// [`PortError::code`] gives the code of that kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortError {
    /// The file, object, directory or program does not exist.
    NotFound(Place),
    /// A source or a storage cannot be reached.
    Unreachable(Cause),
    /// The disk or the quota is full.
    StorageFull(Cause),
    /// Access was denied.
    AccessDenied(Cause),
    /// A file or an object cannot be decoded.
    Undecodable(Cause),
    /// The operation failed, and its cause is of none of the known kinds.
    Failed(Message),
    /// A conditional write was refused, and nothing was written: the file or object already
    /// exists, or it changed since it was read.
    Conflict(String),
    /// DuckDB refused a statement: a parser, catalog or binder error in its text, which the
    /// user can fix.
    Refused {
        /// The message of DuckDB.
        said: String,
        /// The line of the statement where DuckDB found it, from 1.
        line: Option<usize>,
    },
    /// A column type that is not a DuckDB scalar type Mergus writes into DDL.
    UnsupportedType(String),
    /// A DuckDB extension is not in its cache directory and cannot be downloaded from its
    /// host (MG-REQ-0194.3).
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
    UnverifiedTls {
        /// The connection, without its password (MG-REQ-1002).
        connection: String,
        /// The `sslmode` it sets.
        sslmode: String,
    },
    /// A DuckLake store that exists is encrypted and the project says that it is not, or the
    /// other way (MG-REQ-0543.3). Nothing was changed.
    OtherEncryption {
        /// The database of the catalog, without its connection.
        catalog: String,
        /// Whether the store is encrypted.
        encrypted: bool,
    },
    /// Other writers of the same database kept this one from writing, up to the limit of tries
    /// (MG-REQ-0532.4). Nothing was written.
    Contended {
        /// The database's own text.
        detail: String,
    },
    /// The folder of a DuckLake store was moved or copied without a data file its current version
    /// needs (MG-REQ-0530.3). Nothing was changed.
    MovedWithoutData {
        /// The path the file must have.
        file: String,
        /// The folder of the data today.
        folder: String,
    },
    /// The catalog of a store whose place does not follow its `location` remembers that its data
    /// is in another folder or prefix than the one given (MG-REQ-0530.6).
    OtherDataPath {
        /// The place the catalog remembers.
        remembered: String,
        /// The place the project gives.
        given: String,
    },
    /// The connection value of a PostgreSQL source already sets a libpq parameter that
    /// Mergus sets for a protected session (MG-REQ-0429.3). The value is never shown.
    SessionParameterSet {
        /// The name the source is attached as.
        source_name: String,
        /// The parameter, `application_name` or `options`.
        parameter: String,
    },
    /// No Python interpreter was found: neither the configured one, nor one in the project's
    /// `.venv`, nor one on the search path. `searched` lists what was tried, in order.
    PythonNotFound {
        /// The interpreters tried, in order.
        searched: Vec<String>,
    },
    /// An operation did not finish in time.
    TimedOut {
        /// Where it timed out: the target is the program or the host.
        place: Place,
        /// The limit it reached and was stopped at; `None` when the operating system set the
        /// limit.
        after: Option<Duration>,
    },
    /// A Python file is not valid Python. The message is the interpreter's; lines and columns
    /// start at 1, and a column counts characters.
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
    Unconfined(Message),
    /// The run's cancel token was set while the operation ran: DuckDB interrupted the
    /// statement, which wrote nothing more (MG-REQ-0708.1). It is not a failure.
    Cancelled,
    /// A session locked for project text refused a statement (MG-REQ-0134.1): DuckDB gave a
    /// Permission Error, or an Invalid Input Error ending with "the configuration has been
    /// locked". DuckDB's text, which can quote a path or a URL, is not kept.
    LockRefused {
        /// The kind of access refused.
        access: RefusedAccess,
    },
}

impl PortError {
    /// Returns what a person reads of the error, as [`Message::text`] gives it: a
    /// `mergus_contracts::Text`.
    #[must_use]
    pub fn text<T, V>(&self) -> T
    where
        T: From<(&'static str, Vec<(&'static str, V)>)>,
        V: From<String> + From<T>,
    {
        self.message().text()
    }

    // size: one table: the message of each error
    /// The key of the error and its variables.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::NotFound(place) => place.message("ports-not-found"),
            Self::Unreachable(cause) => cause.message("ports-unreachable"),
            Self::StorageFull(cause) => cause.message("ports-storage-full"),
            Self::AccessDenied(cause) => cause.message("ports-access-denied"),
            Self::Undecodable(cause) => cause.message("ports-undecodable"),
            Self::Failed(message) | Self::Unconfined(message) => message.clone(),
            Self::Conflict(target) => message!("ports-conflict", target),
            Self::Refused { said, .. } => message!("ports-refused", detail = said),
            Self::UnsupportedType(name) => {
                message!("ports-unsupported-type", name)
            }
            Self::ExtensionUnavailable {
                extension,
                host,
                cache_dir,
            } => message!(
                "ports-extension-unavailable",
                extension,
                directory = shown(cache_dir),
                host
            ),
            Self::ExtensionRejected {
                extension,
                cache_dir,
                detail,
            } => message!(
                "ports-extension-rejected",
                extension,
                directory = shown(cache_dir),
                detail
            ),
            Self::PythonNotFound { searched } => {
                message!("ports-python-not-found", searched = searched.join(", "))
            }
            Self::TimedOut { place, after } => timed_out(place, *after),
            Self::PythonSyntax { message, .. } => {
                message!("ports-python-syntax", detail = message)
            }
            Self::Cancelled => message!("ports-cancelled"),
            Self::LockRefused { access } => {
                message!("ports-lock-refused", access = access.message())
            }
            Self::UnverifiedTls {
                connection,
                sslmode,
            } => message!("ports-unverified-tls", connection, sslmode),
            Self::OtherEncryption {
                catalog,
                encrypted: true,
            } => message!("ports-encrypted-catalog", catalog),
            Self::OtherEncryption { catalog, .. } => message!("ports-unencrypted-catalog", catalog),
            Self::Contended { detail } => message!("ports-contended", detail),
            Self::MovedWithoutData { file, folder } => {
                message!("ports-moved-without-data", file, folder)
            }
            Self::OtherDataPath { remembered, given } => {
                message!("ports-other-data-path", remembered, given)
            }
            Self::SessionParameterSet {
                source_name,
                parameter,
            } => message!("ports-session-parameter-set", source_name, parameter),
        }
    }

    /// Returns the `MG-####` code of an error the user can fix (MG-REQ-0008), that of its kind
    /// for a failure of a known kind (MG-REQ-0153); `None` for the others, which the caller
    /// reports with its own code. A code another rule gives to the failure wins
    /// (MG-REQ-0153.2).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::SessionParameterSet { .. } => Some("MG-0410"),
            Self::OtherEncryption { .. } => Some("MG-0512"),
            Self::Contended { .. } => Some("MG-0515"),
            Self::UnverifiedTls { .. } => Some("MG-1013"),
            Self::ExtensionRejected { .. } => Some("MG-1014"),
            Self::LockRefused { .. } => Some("MG-0103"),
            Self::Unconfined(_) => Some("MG-0649"),
            _ => self.kind_code(),
        }
    }

    /// Returns the `MG-####` code of the kind of the failure, one of the six of MG-REQ-0153;
    /// `None` for a failure of another kind. A caller whose rule gives the failure a code of
    /// its own uses it to keep that code (MG-REQ-0153.2).
    #[must_use]
    pub fn kind_code(&self) -> Option<&'static str> {
        match self {
            Self::Unreachable(_) | Self::ExtensionUnavailable { .. } => Some("MG-0104"),
            Self::TimedOut { .. } => Some("MG-0105"),
            Self::StorageFull(_) => Some("MG-0106"),
            Self::AccessDenied(_) => Some("MG-0107"),
            Self::NotFound(_) | Self::PythonNotFound { .. } | Self::MovedWithoutData { .. } => {
                Some("MG-0108")
            }
            Self::Undecodable(_) => Some("MG-0109"),
            Self::SessionParameterSet { .. }
            | Self::UnverifiedTls { .. }
            | Self::ExtensionRejected { .. }
            | Self::LockRefused { .. }
            | Self::Unconfined(_)
            | Self::Failed(_)
            | Self::Conflict(_)
            | Self::Refused { .. }
            | Self::UnsupportedType(_)
            | Self::OtherEncryption { .. }
            | Self::Contended { .. }
            | Self::OtherDataPath { .. }
            | Self::PythonSyntax { .. }
            | Self::Cancelled => None,
        }
    }
}

/// The key and the variables, for a programmer; a person reads [`PortError::text`].
impl fmt::Display for PortError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message().fmt(formatter)
    }
}

impl std::error::Error for PortError {}

/// `path`, as a message shows it.
fn shown(path: &Path) -> String {
    path.display().to_string()
}

/// The message of [`PortError::TimedOut`].
fn timed_out(place: &Place, after: Option<Duration>) -> Message {
    match after {
        None => place.message("ports-timed-out"),
        Some(after) => place
            .message("ports-stopped")
            .with("after", format!("{after:?}")),
    }
}

/// What DuckDB says in `text`, without the lines that show the statement, and the line of the
/// statement that it names, from 1.
#[must_use]
pub fn said_of(text: &str) -> (&str, Option<usize>) {
    let (said, place) = text.split_once("\n\nLINE ").unwrap_or((text, ""));
    let line = place.split_once(':').map(|(line, _)| line.parse().ok());
    (said, line.flatten())
}

#[cfg(test)]
mod tests {
    use super::said_of;

    #[test]
    fn mg_req_0604_what_duckdb_says_names_its_line() {
        let said = "Binder Error: no column\nCandidates: \"id\"\n\nLINE 12: SELECT x\n   ^";
        let words = "Binder Error: no column\nCandidates: \"id\"";
        assert_eq!(said_of(said), (words, Some(12)));
        assert_eq!(said_of(words), (words, None));
        assert_eq!(said_of("Error\n\nLINE here: x"), ("Error", None));
    }
}
