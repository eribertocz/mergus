//! INV-06 asserted at runtime (MG-REQ-0145): every secret value the process reads is
//! remembered, so that what it writes can be checked for it before it leaves the process.
//!
//! [`Witness`] wraps the ports a secret is read through: an environment variable
//! `MERGUS_SECRET_<NAME>` read through [`Witness::environment`], and an entry of the keychain
//! service [`KEYCHAIN_SERVICE`] read or written through [`Witness::keychain`]. A secret file
//! is remembered when [`SecretPlaces`](crate::SecretPlaces) reads it. The values are kept as [`SecretString`], zeroized when the witness is dropped.

use mergus_contracts::{Text, Told, displayed, text};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use mergus_ports::{Environment, Keychain, PortError};
use secrecy::{ExposeSecret, SecretString};

use crate::KEYCHAIN_SERVICE;

/// The prefix of the environment variables that hold a secret (MG-REQ-1001.1).
pub(crate) const SECRET_VARIABLE: &str = "MERGUS_SECRET_";

/// The invariant the witness asserts, as its errors name it.
pub const INV_06: &str = "INV-06";

/// The secret values the process read.
#[derive(Default)]
pub struct Witness {
    values: Mutex<Vec<SecretString>>,
}

impl Witness {
    /// A witness that has seen no value.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `inner`, whose `MERGUS_SECRET_*` values the witness remembers when they are read.
    #[must_use]
    pub fn environment<'a>(&'a self, inner: &'a dyn Environment) -> WitnessedEnvironment<'a> {
        WitnessedEnvironment {
            inner,
            witness: self,
        }
    }

    /// `inner`, whose values of service [`KEYCHAIN_SERVICE`] the witness remembers when they
    /// are read or written.
    #[must_use]
    pub fn keychain<'a>(&'a self, inner: &'a dyn Keychain) -> WitnessedKeychain<'a> {
        WitnessedKeychain {
            inner,
            witness: self,
        }
    }

    /// `inner`, named `output`, which refuses to write bytes that hold a secret value the
    /// process read: the write fails with an error of kind [`io::ErrorKind::InvalidData`]
    /// whose message is that of [`SecretLeak`], and nothing of it is written.
    pub fn writer<W: Write>(&self, output: Text, inner: W) -> WitnessedWrite<'_, W> {
        WitnessedWrite {
            inner,
            output,
            witness: self,
        }
    }

    /// Whether `bytes` hold a secret value the process read. An empty value is never looked
    /// for: it is in every text.
    #[must_use]
    pub fn holds(&self, bytes: &[u8]) -> bool {
        let values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        values.iter().any(|value| {
            let value = value.expose_secret().as_bytes();
            !value.is_empty() && bytes.windows(value.len()).any(|window| window == value)
        })
    }

    /// Checks that `bytes`, about to be written to `output`, hold no secret value.
    ///
    /// # Errors
    ///
    /// Fails with [`SecretLeak`], which names `output` and never the value, when they do.
    pub fn check(&self, output: &Text, bytes: &[u8]) -> Result<(), SecretLeak> {
        if self.holds(bytes) {
            return Err(SecretLeak {
                output: output.clone(),
            });
        }
        Ok(())
    }

    pub(crate) fn remember(&self, value: &str) {
        if value.is_empty() {
            return;
        }
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        if !values.iter().any(|known| known.expose_secret() == value) {
            values.push(SecretString::from(value.to_owned()));
        }
    }
}

/// An output that holds a secret value: INV-06 does not hold (MG-REQ-0145). It names the
/// output, never the value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct SecretLeak {
    /// The output that holds it, such as `standard error`.
    pub output: Text,
}

impl Told for SecretLeak {
    fn text(&self) -> Text {
        text!(
            "security-secret-leak",
            invariant = INV_06,
            output = &self.output
        )
    }
}

displayed!(SecretLeak);

/// An [`Environment`] whose secret values a [`Witness`] remembers.
pub struct WitnessedEnvironment<'a> {
    inner: &'a dyn Environment,
    witness: &'a Witness,
}

impl Environment for WitnessedEnvironment<'_> {
    fn args(&self) -> Vec<String> {
        self.inner.args()
    }

    fn current_dir(&self) -> Result<PathBuf, PortError> {
        self.inner.current_dir()
    }

    fn var(&self, name: &str) -> Option<String> {
        let value = self.inner.var(name)?;
        if name.starts_with(SECRET_VARIABLE) {
            self.witness.remember(&value);
        }
        Some(value)
    }

    fn names(&self) -> Vec<String> {
        self.inner.names()
    }

    fn config_dir(&self) -> Option<PathBuf> {
        self.inner.config_dir()
    }

    fn cache_dir(&self) -> Option<PathBuf> {
        self.inner.cache_dir()
    }

    fn account(&self) -> Result<String, PortError> {
        self.inner.account()
    }

    fn host_name(&self) -> Option<String> {
        self.inner.host_name()
    }

    fn display_language(&self) -> Option<String> {
        self.inner.display_language()
    }
}

/// A [`Keychain`] whose secret values a [`Witness`] remembers.
pub struct WitnessedKeychain<'a> {
    inner: &'a dyn Keychain,
    witness: &'a Witness,
}

impl Keychain for WitnessedKeychain<'_> {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, PortError> {
        let value = self.inner.get(service, account)?;
        if service == KEYCHAIN_SERVICE
            && let Some(value) = &value
        {
            self.witness.remember(value);
        }
        Ok(value)
    }

    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), PortError> {
        if service == KEYCHAIN_SERVICE {
            self.witness.remember(value);
        }
        self.inner.set(service, account, value)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), PortError> {
        self.inner.delete(service, account)
    }
}

/// A [`Write`] that refuses to write a secret value a [`Witness`] remembers.
pub struct WitnessedWrite<'a, W> {
    inner: W,
    output: Text,
    witness: &'a Witness,
}

impl<W: Write> Write for WitnessedWrite<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.witness
            .check(&self.output, buf)
            .map_err(|leak| io::Error::new(io::ErrorKind::InvalidData, leak))?;
        self.inner.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
