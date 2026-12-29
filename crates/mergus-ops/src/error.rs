//! The errors of `mergus-ops`.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;
use thiserror::Error;

/// A failure of the journal, the logs or operations.
#[derive(Debug, Error)]
pub enum OpsError {
    /// A file or directory cannot be written, read or removed.
    File {
        /// The path.
        path: String,
        /// The port error.
        source: PortError,
    },
    /// Operations cannot be opened, read or written.
    Database {
        /// Its file, or the reference of the secret of its connection.
        name: String,
        /// The port error.
        source: PortError,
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
    /// Whether another command wrote operations at the same time, so that the same work can be
    /// tried again (MG-REQ-0536.5).
    pub(crate) fn met_another_writer(&self) -> bool {
        matches!(
            self,
            Self::Database {
                source: PortError::Contended { .. },
                ..
            }
        )
    }
}

impl Told for OpsError {
    fn text(&self) -> Text {
        match self {
            Self::File { path, source } => {
                text!("ops-file", path, source = source.text::<Text, _>())
            }
            Self::Database { name, source } => {
                text!("ops-database", name, source = source.text::<Text, _>())
            }
            Self::Journal { path, line, reason } => text!("ops-journal", line, path, reason),
            Self::SecretLeak(detail) => detail.clone(),
            Self::LogValue { what, value } => text!("ops-log-value", what, value),
        }
    }
}

displayed!(OpsError);
