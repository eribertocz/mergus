//! Where a port failed: the port, the operation and what it worked on (MG-REQ-0153.4).

use std::fmt;
use std::io::{self, ErrorKind};

use arrow::error::ArrowError;

use crate::PortError;

/// A port, as a diagnostic names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortName {
    /// [`crate::FileSystem`].
    FileSystem,
    /// [`crate::Network`].
    Network,
    /// [`crate::ObjectStore`].
    ObjectStore,
    /// [`crate::SourceConnector`].
    Source,
    /// [`crate::Database`].
    Database,
    /// [`crate::SqlParser`].
    SqlParser,
    /// [`crate::Process`] and [`crate::Spawner`].
    Process,
    /// [`crate::Python`].
    Python,
    /// [`crate::Environment`].
    Environment,
    /// [`crate::Keychain`].
    Keychain,
    /// [`crate::Random`].
    Random,
}

impl fmt::Display for PortName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::FileSystem => "the file system",
            Self::Network => "the network",
            Self::ObjectStore => "the object store",
            Self::Source => "the source connector",
            Self::Database => "the database",
            Self::SqlParser => "the SQL parser",
            Self::Process => "the operating system",
            Self::Python => "the Python runner",
            Self::Environment => "the environment",
            Self::Keychain => "the keychain",
            Self::Random => "the random numbers",
        })
    }
}

/// Where a port failed. It never holds a secret (MG-REQ-1002): a URL is named by its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The port.
    pub port: PortName,
    /// The operation, as a verb whose object is the target: `read`, `send a request to`.
    pub operation: &'static str,
    /// The path, host or program the operation worked on.
    pub target: String,
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} cannot {} `{}`",
            self.port, self.operation, self.target
        )
    }
}

impl Place {
    /// Returns the place where `port` failed to do `operation` on `target`.
    #[must_use]
    pub fn new(port: PortName, operation: &'static str, target: impl Into<String>) -> Self {
        Self {
            port,
            operation,
            target: target.into(),
        }
    }

    /// The port and its operation, for a message that already named the target.
    pub(crate) fn cannot(&self) -> String {
        format!("{} cannot {} it", self.port, self.operation)
    }

    /// Returns this place with the cause `detail`, which the operating system or a library
    /// gives.
    #[must_use]
    pub fn because(self, detail: impl fmt::Display) -> Cause {
        Cause {
            place: self,
            detail: detail.to_string(),
        }
    }

    /// Returns the failure of none of the known kinds at this place.
    #[must_use]
    pub fn failed(&self, detail: impl fmt::Display) -> PortError {
        PortError::Failed(format!("{self}: {detail}"))
    }

    /// Returns the failure `error` at this place: its kind is the one the operating system
    /// gives, never a guess from its text (MG-REQ-0153.1).
    #[must_use]
    pub fn io(self, error: &io::Error) -> PortError {
        match error.kind() {
            ErrorKind::NotFound => PortError::NotFound(self),
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                PortError::AccessDenied(self.because(error))
            }
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                PortError::StorageFull(self.because(error))
            }
            ErrorKind::TimedOut => PortError::TimedOut {
                place: self,
                after: None,
            },
            ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown
            | ErrorKind::StaleNetworkFileHandle => PortError::Unreachable(self.because(error)),
            ErrorKind::InvalidData => PortError::Undecodable(self.because(error)),
            _ => self.failed(error),
        }
    }

    /// Returns the failure `error` of decoding the Arrow data at this place. A file that is cut
    /// ends too early, or is sought before its start: it cannot be decoded.
    #[must_use]
    pub fn decoding(self, error: &ArrowError) -> PortError {
        match error {
            ArrowError::IoError(_, cause)
                if !matches!(
                    cause.kind(),
                    ErrorKind::UnexpectedEof | ErrorKind::InvalidInput
                ) =>
            {
                self.io(cause)
            }
            _ => PortError::Undecodable(self.because(error)),
        }
    }

    /// Returns the failure `error` of writing Arrow data at this place.
    #[must_use]
    pub fn encoding(self, error: &ArrowError) -> PortError {
        match error {
            ArrowError::IoError(_, cause) => self.io(cause),
            _ => self.failed(error),
        }
    }
}

/// Where a port failed, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    /// Where it failed.
    pub place: Place,
    /// The reason the operating system or a library gives; empty when there is none to show.
    pub detail: String,
}

impl Cause {
    /// The reason after a colon, or nothing.
    pub(crate) fn shown(&self) -> String {
        if self.detail.is_empty() {
            String::new()
        } else {
            format!(": {}", self.detail)
        }
    }
}
