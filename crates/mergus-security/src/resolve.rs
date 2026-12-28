//! The resolution chain of MG-REQ-1001, which link of it answers (MG-REQ-1004), and the
//! secret files of MG-REQ-1008.4.

use std::fmt;
use std::path::Path;

use mergus_contracts::Text;
use mergus_ports::{Environment, FileSystem, Keychain, PortError};
use secrecy::SecretString;

use crate::{Reference, SecretError, SecretRef, Witness};

/// The keychain service under which every secret is stored (MG-REQ-1001.2).
pub const KEYCHAIN_SERVICE: &str = "mergus";

/// The link of the chain that answered for a reference. It names a place, never a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretOrigin {
    /// The environment variable [`SecretRef::variable`] is set (MG-REQ-1001.1).
    Environment {
        /// The name of the variable.
        variable: String,
    },
    /// The keychain has an entry of service [`KEYCHAIN_SERVICE`] and account the name
    /// (MG-REQ-1001.2).
    Keychain {
        /// The account of the entry: the name of the secret.
        account: String,
    },
    /// The file of a `{ file = "<path>" }` holds the value (MG-REQ-1008.4).
    File {
        /// The path of the file, as written.
        path: String,
    },
}

/// Shows the origin as `mergus doctor` prints it (MG-REQ-1004.1): `environment
/// MERGUS_SECRET_<NAME>`, `keychain mergus/<name>` or `file <path>`.
impl fmt::Display for SecretOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Environment { variable } => write!(formatter, "environment {variable}"),
            Self::Keychain { account } => {
                write!(formatter, "keychain {KEYCHAIN_SERVICE}/{account}")
            }
            Self::File { path } => write!(formatter, "file {path}"),
        }
    }
}

/// Resolves `reference` by the first place that answers (MG-REQ-1001):
///
/// 1. the environment variable [`SecretRef::variable`], even when it is set to an empty value;
/// 2. the entry of `keychain` of service [`KEYCHAIN_SERVICE`] and account the name.
///
/// No other place is looked at: no `.env` file is read (MG-REQ-1005).
///
/// # Errors
///
/// Fails with [`SecretError::NotFound`] when neither answers, naming the reference and both
/// places (MG-REQ-1001.3). A keychain that fails does not answer; its error is kept.
pub fn resolve(
    reference: &SecretRef,
    environment: &dyn Environment,
    keychain: &dyn Keychain,
) -> Result<SecretString, SecretError> {
    chain(reference, environment, keychain).map(|(_, value)| value)
}

/// Returns which link of the chain of [`resolve`] answers for `reference`, and not the value,
/// which is dropped at once: for `mergus doctor` (MG-REQ-1004).
///
/// # Errors
///
/// Fails exactly as [`resolve`] does, when neither place answers.
pub fn origin(
    reference: &SecretRef,
    environment: &dyn Environment,
    keychain: &dyn Keychain,
) -> Result<SecretOrigin, SecretError> {
    chain(reference, environment, keychain).map(|(origin, _)| origin)
}

/// The chain of MG-REQ-1001: the value and the link that gave it.
fn chain(
    reference: &SecretRef,
    environment: &dyn Environment,
    keychain: &dyn Keychain,
) -> Result<(SecretOrigin, SecretString), SecretError> {
    let variable = reference.variable();
    if let Some(value) = environment.var(&variable) {
        return Ok((
            SecretOrigin::Environment { variable },
            SecretString::from(value),
        ));
    }
    let failure = match keychain.get(KEYCHAIN_SERVICE, reference.name()) {
        Ok(Some(value)) => {
            let account = reference.name().to_owned();
            return Ok((
                SecretOrigin::Keychain { account },
                SecretString::from(value),
            ));
        }
        Ok(None) => None,
        Err(error) => Some(error),
    };
    Err(SecretError::NotFound {
        reference: reference.clone(),
        keychain: failure,
    })
}

/// Where the references of a project are resolved: a name by the chain of [`resolve`], a
/// file from the project's files only (MG-REQ-1008.4).
#[derive(Clone, Copy)]
pub struct SecretPlaces<'a> {
    /// The environment a name resolves from first.
    pub environment: &'a dyn Environment,
    /// The keychain it resolves from next.
    pub keychain: &'a dyn Keychain,
    /// The files a path is read from.
    pub files: &'a dyn FileSystem,
    /// The directory of `project.toml`, which a relative path starts at.
    pub root: &'a Path,
    /// The witness that remembers the value of a file; the environment and the keychain
    /// given are already those it wraps (MG-REQ-0145). `None` remembers nothing.
    pub witness: Option<&'a Witness>,
}

impl SecretPlaces<'_> {
    /// Resolves `reference`, the value of the configuration key `key`.
    ///
    /// # Errors
    ///
    /// Fails as [`resolve`] does for a name, and with [`SecretError::File`] when the file is
    /// missing, cannot be read, is not UTF-8 or is empty (MG-REQ-1008.5).
    pub fn resolve(&self, reference: &Reference, key: &str) -> Result<SecretString, SecretError> {
        match reference {
            Reference::Name(name) => resolve(name, self.environment, self.keychain),
            Reference::File(path) => self.file(path, key),
        }
    }

    /// Returns where the value of `reference`, held by `key`, comes from, and not the value.
    ///
    /// # Errors
    ///
    /// Fails exactly as [`SecretPlaces::resolve`] does.
    pub fn origin(&self, reference: &Reference, key: &str) -> Result<SecretOrigin, SecretError> {
        match reference {
            Reference::Name(name) => origin(name, self.environment, self.keychain),
            Reference::File(path) => self
                .file(path, key)
                .map(|_| SecretOrigin::File { path: path.clone() }),
        }
    }

    /// The value in the file `path`: its whole content, without one trailing line ending.
    fn file(&self, path: &str, key: &str) -> Result<SecretString, SecretError> {
        let failed = |problem: Text| SecretError::File {
            key: key.to_owned(),
            path: path.to_owned(),
            problem,
        };
        let bytes = self
            .files
            .read(&self.root.join(path))
            .map_err(|error| match error {
                PortError::NotFound(_) => failed(Text::new("security-file-missing")),
                error => failed(
                    Text::new("security-file-unreadable").with("error", error.text::<Text, _>()),
                ),
            })?;
        // The error of the conversion holds the bytes, so it is dropped here.
        let mut text =
            String::from_utf8(bytes).map_err(|_| failed(Text::new("security-file-not-utf8")))?;
        if text.ends_with('\n') {
            text.pop();
            if text.ends_with('\r') {
                text.pop();
            }
        }
        if text.is_empty() {
            return Err(failed(Text::new("security-file-empty")));
        }
        if let Some(witness) = self.witness {
            witness.remember(&text);
        }
        Ok(SecretString::from(text))
    }
}
