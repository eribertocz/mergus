//! Keyed pseudonyms of MG-REQ-1033: the key `pii_key`, the forms of normalization and the
//! HMAC-SHA256 pseudonym.

use mergus_contracts::{Text, Told, displayed, text};
use std::fmt;

use hmac::{Hmac, Mac};
use mergus_ports::{Environment, Keychain};
use mergus_project::is_dev;
use secrecy::{ExposeSecret, SecretString};
use sha2::Sha256;

use crate::{SecretError, SecretRef, resolve};

/// The name of the secret that holds the pseudonym key (MG-REQ-1033.1).
pub const PII_KEY: &str = "pii_key";

/// The name of the secret that holds the key of every `dev-*` environment (MG-REQ-1033.4).
pub const PII_KEY_DEV: &str = "pii_key_dev";

/// The name of the secret that holds the key of `environment` (MG-REQ-1033.1, MG-REQ-1033.4).
#[must_use]
pub fn pii_key_name(environment: &str) -> &'static str {
    if is_dev(environment) {
        PII_KEY_DEV
    } else {
        PII_KEY
    }
}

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
/// are `MG-1003`, fixed by `mergus secret set` with that name (MG-REQ-1033.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PiiKeyError {
    /// The secret of the name does not resolve.
    Missing {
        /// The name of the secret.
        name: &'static str,
        /// Why it does not resolve.
        error: Box<SecretError>,
    },
    /// The secret of the name is shorter than [`PII_KEY_MIN_BYTES`] bytes.
    TooShort(&'static str),
}

impl PiiKeyError {
    /// Returns the `MG-####` code of the error: `MG-1003`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-1003"
    }

    /// Returns the command that fixes the error.
    #[must_use]
    pub fn fix(&self) -> String {
        let (Self::Missing { name, .. } | Self::TooShort(name)) = self;
        format!("mergus secret set {name}")
    }
}

impl Told for PiiKeyError {
    fn text(&self) -> Text {
        match self {
            Self::Missing { name, error } => text!("security-missing", error, name),
            Self::TooShort(detail) => text!(
                "security-too-short",
                detail,
                pii_key_min_bytes = PII_KEY_MIN_BYTES
            ),
        }
    }
}

displayed!(PiiKeyError);

/// The per-environment key of pseudonyms, held as the keyed HMAC-SHA256 state, computed
/// once. Its bytes are never printed (MG-REQ-1002).
#[derive(Clone)]
pub struct PiiKey {
    hmac: Hmac<Sha256>,
    masks: bool,
}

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
        Self::named(PII_KEY, key)
    }

    /// Wraps the resolved key of a `dev-*` environment, which also masks the columns decided
    /// `allow` (MG-REQ-1033.4, MG-REQ-1205.3).
    ///
    /// # Errors
    ///
    /// Fails with [`PiiKeyError::TooShort`] when it is shorter than [`PII_KEY_MIN_BYTES`].
    pub fn dev(key: SecretString) -> Result<Self, PiiKeyError> {
        Self::named(PII_KEY_DEV, key)
    }

    /// Wraps the resolved key of the secret `name`.
    fn named(name: &'static str, key: SecretString) -> Result<Self, PiiKeyError> {
        let bytes = key.expose_secret().as_bytes();
        if bytes.len() < PII_KEY_MIN_BYTES {
            return Err(PiiKeyError::TooShort(name));
        }
        // HMAC accepts a key of any length, so this never fails for a key that passed the
        // check above; an error is still reported, never turned into a value.
        Hmac::<Sha256>::new_from_slice(bytes)
            .map(|hmac| Self {
                hmac,
                masks: name == PII_KEY_DEV,
            })
            .map_err(|_| PiiKeyError::TooShort(name))
    }

    /// Whether raw written with the key masks the columns decided `allow`: it is the key of a
    /// `dev-*` environment (MG-REQ-1205.3).
    #[must_use]
    pub fn masks(&self) -> bool {
        self.masks
    }

    /// The number that masks an integer whose text is `value`: the first 8 bytes of the
    /// HMAC-SHA256 of the text, big-endian, modulo 10^15 (MG-REQ-1205.3).
    #[must_use]
    pub fn masked_integer(&self, value: &str) -> i64 {
        const LIMIT: u64 = 1_000_000_000_000_000;
        let mut first = [0; 8];
        for (byte, digested) in first.iter_mut().zip(self.digest(value)) {
            *byte = digested;
        }
        // Below 10^15, so it always fits.
        i64::try_from(u64::from_be_bytes(first) % LIMIT).unwrap_or_default()
    }

    /// The HMAC-SHA256 of the UTF-8 bytes of `text`.
    fn digest(&self, text: &str) -> [u8; 32] {
        let mut mac = self.hmac.clone();
        mac.update(text.as_bytes());
        mac.finalize().into_bytes().into()
    }

    /// The pseudonym of `value`: the lowercase hex of HMAC-SHA256 over the UTF-8 bytes of
    /// the value normalized by `form`, or exactly as given when the decision names no form
    /// (MG-REQ-1033.2), 64 characters. `None` (NULL) stays `None` (MG-REQ-1033.3).
    #[must_use]
    pub fn pseudonym(&self, form: Option<NormalForm>, value: Option<&str>) -> Option<String> {
        let value = value?;
        let normalized = match form {
            Some(form) => form.normalize(value),
            None => value.to_owned(),
        };
        let digest = self.digest(&normalized);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut hex = String::with_capacity(64);
        for byte in digest {
            hex.push(char::from(HEX[usize::from(byte >> 4)]));
            hex.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        Some(hex)
    }
}

/// Resolves the pseudonym key of the environment `name` through the chain of MG-REQ-1001, once
/// per run, and checks its length: the secret [`pii_key_name`], never the other one
/// (MG-REQ-1033.1, MG-REQ-1033.4).
///
/// # Errors
///
/// Fails with [`PiiKeyError::Missing`] when the secret does not resolve, and with
/// [`PiiKeyError::TooShort`] when it is shorter than [`PII_KEY_MIN_BYTES`].
pub fn pii_key(
    name: &str,
    environment: &dyn Environment,
    keychain: &dyn Keychain,
) -> Result<PiiKey, PiiKeyError> {
    let name = pii_key_name(name);
    let key = resolve(&SecretRef::known(name), environment, keychain).map_err(|error| {
        PiiKeyError::Missing {
            name,
            error: Box::new(error),
        }
    })?;
    PiiKey::named(name, key)
}
