//! The errors of the catalog store.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;

/// The code of a publication that lost the race for the pointer (MG-REQ-0248).
const LOST_RACE: &str = "MG-0201";

/// The code of a pointer that is not a pointer document (MG-REQ-0253.4).
const MALFORMED_POINTER: &str = "MG-0203";

/// The code of state newer than the binary (MG-REQ-1541.3).
const NEWER_STATE: &str = "MG-1501";

/// The code of state older than the binary (MG-REQ-1541.2).
const OLDER_STATE: &str = "MG-1504";

/// Why the catalog store could not read or write a document or the pointer.
/// [`CatalogError::code`] gives the code of a lost race and of a malformed pointer; the
/// publication that reports the others gives theirs.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    /// A document or manifest is already stored under this identifier; it is never
    /// overwritten (MG-REQ-0245).
    AlreadyExists {
        /// Its path or key.
        key: String,
    },
    /// Another publication moved the pointer of the environment first: this one moved
    /// nothing (MG-REQ-0248, INV-08).
    Conflict {
        /// The environment.
        environment: String,
    },
    /// The pointer of an environment is not a JSON object with exactly a `manifest_id` and a
    /// `moved_at` (MG-REQ-0253.4).
    MalformedPointer {
        /// Its path or key.
        key: String,
    },
    /// The pending record of an environment is not a JSON object with exactly a `run_id`, a
    /// `manifest_id` and `tables` (MG-REQ-0902.2).
    MalformedPending {
        /// Its path or key.
        key: String,
    },
    /// A withdrawn marker is not a JSON object with exactly a `manifest_id`, a
    /// `withdrawn_at`, a `replaced_by` and a `reason` (MG-REQ-0256).
    MalformedWithdrawal {
        /// Its path or key.
        key: String,
    },
    /// No document or manifest is stored under this identifier.
    NotFound {
        /// Its path or key.
        key: String,
    },
    /// State written by another state version: older state needs `mergus migrate`
    /// (MG-REQ-1541.2), newer state a newer binary (MG-REQ-1541.3).
    StateVersion {
        /// The path or key of the state.
        key: String,
        /// The state version found.
        found: u32,
        /// The state version of the binary.
        binary: u32,
    },
    /// A `state_version` file is not a JSON object with exactly a positive integer
    /// `state_version` (MG-REQ-1541.1).
    MalformedStateVersion {
        /// Its path or key.
        key: String,
    },
    /// The file system or the object store failed.
    Port {
        /// Its path or key.
        key: String,
        /// The error of the port.
        source: PortError,
    },
}

impl CatalogError {
    /// Returns the `MG-####` code of the error: `MG-0201` for a lost race, `MG-0203` for a
    /// malformed pointer, `MG-1501` for state newer than the binary and `MG-1504` for state
    /// older than it, `None` for the others, which the caller reports with its own code.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Conflict { .. } => Some(LOST_RACE),
            Self::MalformedPointer { .. } => Some(MALFORMED_POINTER),
            Self::StateVersion { found, binary, .. } if found > binary => Some(NEWER_STATE),
            Self::StateVersion { .. } => Some(OLDER_STATE),
            Self::AlreadyExists { .. }
            | Self::MalformedPending { .. }
            | Self::MalformedWithdrawal { .. }
            | Self::MalformedStateVersion { .. }
            | Self::NotFound { .. }
            | Self::Port { .. } => None,
        }
    }

    /// The error of a port call on `key`: [`CatalogError::NotFound`] when the port did not
    /// find it, [`CatalogError::Port`] otherwise.
    pub(crate) fn port(key: &str, source: PortError) -> Self {
        match source {
            PortError::NotFound(_) => Self::NotFound {
                key: key.to_owned(),
            },
            source => Self::Port {
                key: key.to_owned(),
                source,
            },
        }
    }
}

impl Told for CatalogError {
    fn text(&self) -> Text {
        match self {
            Self::AlreadyExists { key } => text!("catalog-already-exists", key),
            Self::Conflict { environment } => text!("catalog-conflict", environment),
            Self::MalformedPointer { key } => text!("catalog-malformed-pointer", key),
            Self::MalformedPending { key } => text!("catalog-malformed-pending", key),
            Self::MalformedWithdrawal { key } => text!("catalog-malformed-withdrawal", key),
            Self::NotFound { key } => text!("catalog-not-found", key),
            Self::StateVersion { key, found, binary } => {
                text!("catalog-state-version", key, found, binary)
            }
            Self::MalformedStateVersion { key } => text!("catalog-malformed-state-version", key),
            Self::Port { key, source } => {
                text!("catalog-port", key, source = source.text::<Text, _>())
            }
        }
    }
}

displayed!(CatalogError);
