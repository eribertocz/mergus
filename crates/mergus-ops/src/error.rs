//! The errors of `mergus-ops`.

use mergus_ports::PortError;
use thiserror::Error;

/// A failure of the journal, the logs or the ops database.
#[derive(Debug, Error)]
pub enum OpsError {
    /// A file or directory of the ops directory cannot be written, read or removed.
    #[error("`{path}` cannot be used: {source}")]
    File {
        /// The path.
        path: String,
        /// The port error.
        source: PortError,
    },
    /// The ops database cannot be opened, read or written.
    #[error("the ops database `{path}` cannot be written: {source}")]
    Database {
        /// The path of `ops.duckdb`.
        path: String,
        /// The port error.
        source: PortError,
    },
    /// A line of a journal is not what MG-REQ-1102.2 defines.
    #[error("line {line} of the journal `{path}` is invalid: {reason}")]
    Journal {
        /// The path of the journal.
        path: String,
        /// The line, from 1.
        line: usize,
        /// What is wrong with it.
        reason: String,
    },
    /// A line about to be written holds a secret value the process read (MG-REQ-0145).
    #[error("{0}")]
    SecretLeak(String),
    /// A log name or code does not match its form (MG-REQ-1103.2).
    #[error("the log {what} `{value}` does not match its form")]
    LogValue {
        /// `name` or `code`.
        what: &'static str,
        /// The value refused.
        value: String,
    },
}
