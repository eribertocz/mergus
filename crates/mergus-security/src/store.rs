//! Storing a secret value in the keychain (MG-REQ-1007).

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::{Keychain, PortError};
use secrecy::{ExposeSecret, SecretString};

use crate::{KEYCHAIN_SERVICE, SecretRef};

/// Why a secret value was not stored. It names the reference, never the value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The value is empty; nothing is stored (MG-REQ-1007.3).
    Empty {
        /// The reference whose value was given.
        reference: SecretRef,
    },
    /// The keychain cannot be written; nothing else is stored instead (MG-REQ-1007.4).
    Unwritable {
        /// The reference whose value was given.
        reference: SecretRef,
        /// What the keychain said, which carries no value.
        keychain: PortError,
    },
}

impl StoreError {
    /// Returns the `MG-####` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Empty { .. } => "MG-1001",
            Self::Unwritable { .. } => "MG-1002",
        }
    }
}

impl Told for StoreError {
    fn text(&self) -> Text {
        match self {
            Self::Empty { reference } => text!("security-empty", reference = reference.to_string()),
            Self::Unwritable {
                reference,
                keychain,
            } => text!(
                "security-unwritable",
                reference = reference.to_string(),
                keychain_service = KEYCHAIN_SERVICE,
                reference2 = reference.name(),
                keychain = keychain.text::<Text, _>()
            ),
        }
    }
}

displayed!(StoreError);

/// Checks that `value` may be stored for `reference`, as [`store`] does first, without
/// writing anything: for `mergus secret set --dry-run` (MG-REQ-0192).
///
/// # Errors
///
/// Fails with [`StoreError::Empty`] when `value` is empty.
pub fn check(reference: &SecretRef, value: &SecretString) -> Result<(), StoreError> {
    if value.expose_secret().is_empty() {
        return Err(StoreError::Empty {
            reference: reference.clone(),
        });
    }
    Ok(())
}

/// Stores `value` in `keychain` under the service [`KEYCHAIN_SERVICE`] and the account the
/// name of `reference`, creating or replacing the entry (MG-REQ-1007).
///
/// # Errors
///
/// Fails with [`StoreError::Empty`] when `value` is empty, and with
/// [`StoreError::Unwritable`] when the keychain cannot be written. Nothing is stored then.
pub fn store(
    reference: &SecretRef,
    value: &SecretString,
    keychain: &dyn Keychain,
) -> Result<(), StoreError> {
    check(reference, value)?;
    keychain
        .set(KEYCHAIN_SERVICE, reference.name(), value.expose_secret())
        .map_err(|keychain| StoreError::Unwritable {
            reference: reference.clone(),
            keychain,
        })
}
