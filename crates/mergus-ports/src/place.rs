//! Where a port failed: the port, the operation and what it worked on (MG-REQ-0153.4).

use std::io::{self, ErrorKind};

use arrow::error::ArrowError;

use crate::{Message, PortError, Said};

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

impl PortName {
    /// The port, as the messages of `locales/` name it.
    fn name(self) -> &'static str {
        match self {
            Self::FileSystem => "file-system",
            Self::Network => "network",
            Self::ObjectStore => "object-store",
            Self::Source => "source",
            Self::Database => "database",
            Self::SqlParser => "sql-parser",
            Self::Process => "process",
            Self::Python => "python",
            Self::Environment => "environment",
            Self::Keychain => "keychain",
            Self::Random => "random",
        }
    }
}

/// The operations, each with its name in the messages of `locales/`.
macro_rules! operations {
    ($($(#[$doc:meta])* $operation:ident = $name:literal,)*) => {
        /// What a port was doing to its target when it failed.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Operation {
            $($(#[$doc])* $operation,)*
        }

        impl Operation {
            /// The operation, as the messages of `locales/` name it.
            fn name(self) -> &'static str {
                match self {
                    $(Self::$operation => $name,)*
                }
            }
        }
    };
}

operations! {
    /// To answer from it.
    AnswerFrom = "answer-from",
    /// To append it.
    Append = "append",
    /// To attach it.
    Attach = "attach",
    /// To connect to it.
    ConnectTo = "connect-to",
    /// To copy it.
    Copy = "copy",
    /// To create it.
    Create = "create",
    /// To delete it.
    Delete = "delete",
    /// To describe it.
    Describe = "describe",
    /// To draw it.
    Draw = "draw",
    /// To enter it.
    Enter = "enter",
    /// To find it.
    Find = "find",
    /// To flush it.
    Flush = "flush",
    /// To get it.
    Get = "get",
    /// To interrupt it.
    Interrupt = "interrupt",
    /// To list it.
    List = "list",
    /// To lock it.
    Lock = "lock",
    /// To open it.
    Open = "open",
    /// To parse it.
    Parse = "parse",
    /// To put it.
    Put = "put",
    /// To read it.
    Read = "read",
    /// To receive from it.
    ReceiveFrom = "receive-from",
    /// To remove it.
    Remove = "remove",
    /// To rename it.
    Rename = "rename",
    /// To resolve it.
    Resolve = "resolve",
    /// To run it.
    Run = "run",
    /// To send request to it.
    SendRequestTo = "send-request-to",
    /// To send to it.
    SendTo = "send-to",
    /// To start it.
    Start = "start",
    /// To stop it.
    Stop = "stop",
    /// To wait for it.
    WaitFor = "wait-for",
    /// To write it.
    Write = "write",
}

/// Where a port failed. It never holds a secret (MG-REQ-1002): a URL is named by its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The port.
    pub port: PortName,
    /// The operation.
    pub operation: Operation,
    /// The path, host or program the operation worked on.
    pub target: Said,
}

impl Place {
    /// Returns the place where `port` failed to do `operation` on `target`.
    #[must_use]
    pub fn new(port: PortName, operation: Operation, target: impl Into<Said>) -> Self {
        Self {
            port,
            operation,
            target: target.into(),
        }
    }

    /// The message `key` with the variables of this place.
    pub(crate) fn message(&self, key: &'static str) -> Message {
        Message::new(key)
            .with("port", self.port.name())
            .with("operation", self.operation.name())
            .with("target", &self.target)
    }

    /// Returns this place with the cause `detail`: what the operating system or a library
    /// says, or a [`Message`].
    #[must_use]
    pub fn because(self, detail: impl Into<Said>) -> Cause {
        Cause {
            place: self,
            detail: Some(detail.into()),
        }
    }

    /// Returns this place without a cause to show.
    #[must_use]
    pub fn unexplained(self) -> Cause {
        Cause {
            place: self,
            detail: None,
        }
    }

    /// Returns the failure of none of the known kinds at this place, with its cause as
    /// [`Place::because`] takes it.
    #[must_use]
    pub fn failed(&self, detail: impl Into<Said>) -> PortError {
        PortError::Failed(self.message("ports-failed").with("detail", detail))
    }

    /// Returns the failure `error` at this place: its kind is the one the operating system
    /// gives, never a guess from its text (MG-REQ-0153.1).
    #[must_use]
    pub fn io(self, error: &io::Error) -> PortError {
        match error.kind() {
            ErrorKind::NotFound => PortError::NotFound(self),
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                PortError::AccessDenied(self.because(error.to_string()))
            }
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                PortError::StorageFull(self.because(error.to_string()))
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
            | ErrorKind::StaleNetworkFileHandle => {
                PortError::Unreachable(self.because(error.to_string()))
            }
            ErrorKind::InvalidData => PortError::Undecodable(self.because(error.to_string())),
            _ => self.failed(error.to_string()),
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
            _ => PortError::Undecodable(self.because(error.to_string())),
        }
    }

    /// Returns the failure `error` of writing Arrow data at this place.
    #[must_use]
    pub fn encoding(self, error: &ArrowError) -> PortError {
        match error {
            ArrowError::IoError(_, cause) => self.io(cause),
            _ => self.failed(error.to_string()),
        }
    }
}

/// Where a port failed, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    /// Where it failed.
    pub place: Place,
    /// The reason the operating system or a library gives, when there is one to show.
    pub detail: Option<Said>,
}

impl Cause {
    /// The message `key` with the variables of the place and of the reason.
    pub(crate) fn message(&self, key: &'static str) -> Message {
        let message = self.place.message(key);
        match &self.detail {
            Some(detail) => message.with("explained", "yes").with("detail", detail),
            None => message.with("explained", "no").with("detail", ""),
        }
    }
}
