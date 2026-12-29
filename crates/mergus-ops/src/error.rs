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
    /// The ops database is of another state version than the binary: nothing was written to it
    /// (MG-REQ-1546.2).
    StateVersion {
        /// The path of `ops.duckdb`.
        path: String,
        /// The state version found, `0` when it has none.
        found: u32,
        /// The state version of the binary.
        binary: u32,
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
    SecretLeak(Text),
    /// A log name or code does not match its form (MG-REQ-1103.2).
    LogValue {
        /// `name` or `code`.
        what: &'static str,
        /// The value refused.
        value: String,
    },
}

impl OpsError {
    /// The `MG-####` code of the error when it has its own: `MG-1501` for an ops database newer
    /// than the binary and `MG-1504` for an older one; `None` for the others, which the caller
    /// reports with its own code.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::StateVersion { found, binary, .. } if found > binary => Some("MG-1501"),
            Self::StateVersion { .. } => Some("MG-1504"),
            _ => None,
        }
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
            Self::StateVersion {
                path,
                found,
                binary,
            } if found > binary => text!("ops-newer", path, found, binary),
            Self::StateVersion {
                path,
                found,
                binary,
            } => text!("ops-older", path, found, binary),
            Self::Journal { path, line, reason } => text!("ops-journal", line, path, reason),
            Self::SecretLeak(detail) => detail.clone(),
            Self::LogValue { what, value } => text!("ops-log-value", what, value),
        }
    }
}

displayed!(OpsError);
