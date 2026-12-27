//! The errors of `mergus-ops`.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;
use thiserror::Error;

/// A failure of the journal, the logs or the ops database.
#[derive(Debug, Error)]
pub enum OpsError {
    /// A file or directory of the ops directory cannot be written, read or removed.
    File {
        /// The path.
        path: String,
        /// The port error.
        source: PortError,
    },
    /// The ops database cannot be opened, read or written.
    Database {
        /// The path of `ops.duckdb`.
        path: String,
        /// The port error.
        source: PortError,
    },
    /// The ops database is of a newer `mergus_ops` version than the binary: nothing was
    /// written to it (MG-REQ-1547.3, MG-REQ-1541.3).
    NewerDatabase {
        /// The path of `ops.duckdb`.
        path: String,
        /// The version found.
        found: String,
        /// The version of the binary.
        binary: String,
    },
    /// The ops database is of a `mergus_ops` version no migration starts from
    /// (MG-REQ-1547.1).
    UnknownVersion {
        /// The path of `ops.duckdb`.
        path: String,
        /// The version found.
        found: String,
    },
    /// An ops table exists with another shape than its version defines: it is refused, never
    /// left as it is (MG-REQ-1547.2).
    Shape {
        /// The path of `ops.duckdb`.
        path: String,
        /// The table.
        table: String,
        /// The version of the database.
        version: String,
    },
    /// A line of a journal is not what MG-REQ-1102.2 defines.
    Journal {
        /// The path of the journal.
        path: String,
        /// The line, from 1.
        line: usize,
        /// What is wrong with it.
        reason: Text,
    },
    /// A line about to be written holds a secret value the process read (MG-REQ-0145).
    SecretLeak(String),
    /// A log name or code does not match its form (MG-REQ-1103.2).
    LogValue {
        /// `name` or `code`.
        what: &'static str,
        /// The value refused.
        value: String,
    },
}

impl OpsError {
    /// The `MG-####` code of the error when it has its own: `MG-1501` for an ops database
    /// newer than the binary (MG-REQ-1541.3); `None` for the others, which the caller reports
    /// with its own code.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        matches!(self, Self::NewerDatabase { .. }).then_some("MG-1501")
    }
}

impl Told for OpsError {
    fn text(&self) -> Text {
        match self {
            Self::File { path, source } => {
                text!("ops-file", path, source = source.text::<Text, _>())
            }
            Self::Database { path, source } => {
                text!("ops-database", path, source = source.text::<Text, _>())
            }
            Self::NewerDatabase {
                path,
                found,
                binary,
            } => text!("ops-newer-database", path, found, binary),
            Self::UnknownVersion { path, found } => text!("ops-unknown-version", path, found),
            Self::Shape {
                path,
                table,
                version,
            } => text!("ops-shape", table, path, version),
            Self::Journal { path, line, reason } => text!("ops-journal", line, path, reason),
            Self::SecretLeak(detail) => text!("ops-secret-leak", detail),
            Self::LogValue { what, value } => text!("ops-log-value", what, value),
        }
    }
}

displayed!(OpsError);
