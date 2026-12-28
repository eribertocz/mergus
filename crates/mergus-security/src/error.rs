//! The error of secret resolution.

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;

use crate::{KEYCHAIN_SERVICE, SecretRef};

/// Why a secret reference could not be resolved. It names places, never a value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    /// Neither the environment variable [`SecretRef::variable`] nor the keychain entry of
    /// service [`KEYCHAIN_SERVICE`] and account [`SecretRef::name`] answered (MG-REQ-1001.3).
    NotFound {
        /// The reference that was resolved.
        reference: SecretRef,
        /// Why the keychain could not answer, when it failed rather than having no entry.
        keychain: Option<PortError>,
    },
    /// The file of a reference gives no value (MG-REQ-1008.5).
    File {
        /// The configuration key that holds the reference.
        key: String,
        /// The path of the file, as written.
        path: String,
        /// What is wrong with it, and nothing of its content.
        problem: mergus_contracts::Text,
    },
}

impl SecretError {
    /// Returns the `MG-####` code of the error: `MG-1003`, a name that does not resolve
    /// (MG-REQ-1004.3), or `MG-1018`, a file that gives no value (MG-REQ-1008.5).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "MG-1003",
            Self::File { .. } => "MG-1018",
        }
    }

    /// Returns the secret, given by its name, that could not be resolved; `None` for a file.
    #[must_use]
    pub fn reference(&self) -> Option<&SecretRef> {
        match self {
            Self::NotFound { reference, .. } => Some(reference),
            Self::File { .. } => None,
        }
    }
}

impl Told for SecretError {
    fn text(&self) -> Text {
        match self {
            Self::NotFound {
                reference,
                keychain,
            } => text!(
                "security-secret-not-found",
                reference = reference.to_string(),
                variable = reference.variable(),
                service = KEYCHAIN_SERVICE,
                account = reference.name(),
                failed = if keychain.is_some() { "yes" } else { "no" },
                keychain = keychain
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default()
            ),
            Self::File { key, path, problem } => text!("security-secret-file", path, key, problem),
        }
    }
}

displayed!(SecretError);
