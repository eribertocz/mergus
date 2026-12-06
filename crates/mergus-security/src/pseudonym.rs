//! Keyed pseudonyms of MG-REQ-1033: the key `pii_key`, the forms of normalization and the
//! HMAC-SHA256 pseudonym.

use std::fmt;

use hmac::{Hmac, Mac};
use mergus_ports::{Environment, Keychain};
use secrecy::{ExposeSecret, SecretString};
use sha2::Sha256;

use crate::{PiiKind, SecretError, SecretRef, resolve};

/// The name of the secret that holds the pseudonym key (MG-REQ-1033.1).
pub const PII_KEY: &str = "pii_key";

/// The shortest key accepted, in bytes (MG-REQ-1033.1).
pub const PII_KEY_MIN_BYTES: usize = 32;

/// How a value is normalized before it is hashed (MG-REQ-1033.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NormalForm {
    /// `{ pseudonymize = "text" }`: trims.
    Text,
    /// `{ pseudonymize = "email" }`: trims and lowercases.
    Email,
    /// `{ pseudonymize = "digits" }`: keeps only the characters `0` to `9`.
    Digits,
}

impl NormalForm {
    /// The form of the short decision `"pseudonymize"`, from the kind the detector names the
    /// column: [`Email`](Self::Email) for an email, [`Digits`](Self::Digits) for a document
    /// or phone number, [`Text`](Self::Text) otherwise.
    #[must_use]
    pub fn for_kind(kind: Option<PiiKind>) -> Self {
        match kind {
            Some(PiiKind::Email) => Self::Email,
            Some(PiiKind::Document | PiiKind::Phone) => Self::Digits,
            _ => Self::Text,
        }
    }

    /// Normalizes `value`, the `VARCHAR` text of the column value.
    #[must_use]
    pub fn normalize(self, value: &str) -> String {
        match self {
            Self::Text => value.trim().to_owned(),
            Self::Email => value.trim().to_lowercase(),
            Self::Digits => value.chars().filter(char::is_ascii_digit).collect(),
        }
    }
}

/// Why the pseudonym key cannot be used. It names the secret, never a value. Both cases
/// are `MG-1003`, fixed by `mergus secret set pii_key` (MG-REQ-1033.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PiiKeyError {
    /// The secret `pii_key` does not resolve.
    #[error("{0}; run `mergus secret set pii_key`")]
    Missing(SecretError),
    /// The secret `pii_key` is shorter than [`PII_KEY_MIN_BYTES`] bytes.
    #[error(
        "secret `secret:pii_key` is shorter than {PII_KEY_MIN_BYTES} bytes; run `mergus \
         secret set pii_key`"
    )]
    TooShort,
}

impl PiiKeyError {
    /// Returns the `MG-####` code of the error: `MG-1003`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-1003"
    }

    /// Returns the command that fixes the error.
    #[must_use]
    pub fn fix(&self) -> &'static str {
        "mergus secret set pii_key"
    }
}

/// The per-environment key of pseudonyms, held as the keyed HMAC-SHA256 state, computed
/// once. Its bytes are never printed (MG-REQ-1002).
#[derive(Clone)]
pub struct PiiKey(Hmac<Sha256>);

/// Shows no key material.
impl fmt::Debug for PiiKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PiiKey([REDACTED])")
    }
}

impl PiiKey {
    /// Wraps a resolved key.
    ///
    /// # Errors
    ///
    /// Fails with [`PiiKeyError::TooShort`] when it is shorter than [`PII_KEY_MIN_BYTES`].
    pub fn new(key: SecretString) -> Result<Self, PiiKeyError> {
        let bytes = key.expose_secret().as_bytes();
        if bytes.len() < PII_KEY_MIN_BYTES {
            return Err(PiiKeyError::TooShort);
        }
        // HMAC accepts a key of any length, so this never fails for a key that passed the
        // check above; an error is still reported, never turned into a value.
        Hmac::<Sha256>::new_from_slice(bytes)
            .map(Self)
            .map_err(|_| PiiKeyError::TooShort)
    }

    /// The pseudonym of `value`: the lowercase hex of HMAC-SHA256 over the UTF-8 bytes of
    /// the value normalized by `form`, 64 characters. `None` (NULL) stays `None`
    /// (MG-REQ-1033.3).
    #[must_use]
    pub fn pseudonym(&self, form: NormalForm, value: Option<&str>) -> Option<String> {
        let normalized = form.normalize(value?);
        let mut mac = self.0.clone();
        mac.update(normalized.as_bytes());
        let digest = mac.finalize().into_bytes();
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut hex = String::with_capacity(64);
        for byte in digest {
            hex.push(char::from(HEX[usize::from(byte >> 4)]));
            hex.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        Some(hex)
    }
}

/// Resolves the secret `pii_key` through the chain of MG-REQ-1001, once per run, and checks
/// its length (MG-REQ-1033.1).
///
/// # Errors
///
/// Fails with [`PiiKeyError::Missing`] when the secret does not resolve, and with
/// [`PiiKeyError::TooShort`] when it is shorter than [`PII_KEY_MIN_BYTES`].
pub fn pii_key(
    environment: &dyn Environment,
    keychain: &dyn Keychain,
) -> Result<PiiKey, PiiKeyError> {
    let key =
        resolve(&SecretRef::known(PII_KEY), environment, keychain).map_err(PiiKeyError::Missing)?;
    PiiKey::new(key)
}
