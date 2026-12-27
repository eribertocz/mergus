//! The `PythonInstaller` port: creates the managed Python environment of Polars steps
//! (MG-REQ-0681) and opens the interpreters that may run them (MG-REQ-0682).
//!
//! The port does only what needs the outside world. When an environment is created again, and
//! which ones are removed, is decided by its caller, the same with the simulated one.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Message, PortError, Python, Said, message};

/// The versions an interpreter reports, or those recorded in the binary.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PythonVersions {
    /// The version of Python, such as `3.13.1`.
    pub python: String,
    /// The version of its `polars`.
    pub polars: String,
}

/// Why an environment could not be created (MG-REQ-0681.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PythonInstallError {
    /// A host could not be reached, or did not give the file.
    Unreachable {
        /// The host.
        host: String,
        /// What went wrong.
        detail: Said,
    },
    /// A file could not be written.
    Unwritable {
        /// The file or directory.
        path: PathBuf,
        /// What went wrong.
        detail: Said,
    },
    /// Anything else, such as a download whose SHA-256 is not the recorded one.
    Failed(Message),
}

impl PythonInstallError {
    /// What a person reads of the error.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Unreachable { host, detail } => message!("ports-could-not-reach", host, detail),
            Self::Unwritable { path, detail } => {
                message!("ports-could-not-write", path = path.display(), detail)
            }
            Self::Failed(message) => message.clone(),
        }
    }
}

/// Creates Python environments and opens Python interpreters.
pub trait PythonInstaller: Send + Sync {
    /// Returns the versions recorded in the binary, which every environment it creates has
    /// (MG-REQ-0681.3).
    fn recorded(&self) -> PythonVersions;

    /// Returns the path of the interpreter of the environment at `directory`, whether or not
    /// it exists.
    fn interpreter(&self, directory: &Path) -> PathBuf;

    /// Creates at `directory`, which does not exist, a virtual environment with the recorded
    /// versions and nothing else, using the `uv` it downloads into the directory `uv` when it
    /// is not there yet (MG-REQ-0681.2, MG-REQ-0681.3). It writes in both directories and in
    /// the system's temporary directory only. When it fails, `directory` may be left
    /// incomplete.
    ///
    /// # Errors
    ///
    /// Fails with [`PythonInstallError`], naming the host or the file.
    fn install(&self, directory: &Path, uv: &Path) -> Result<(), PythonInstallError>;

    /// Runs `interpreter`, with exactly the environment `env`, and returns the versions it
    /// reports. It uses no network.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when there is no such interpreter, and with
    /// a [`PortError`] of its kind when it cannot run or cannot import `polars`.
    fn versions(
        &self,
        interpreter: &Path,
        env: &[(String, String)],
    ) -> Result<PythonVersions, PortError>;

    /// Returns `interpreter`, whose children get exactly the environment `env`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::PythonNotFound`] when there is no such interpreter.
    fn open(
        &self,
        interpreter: &Path,
        env: Vec<(String, String)>,
    ) -> Result<Box<dyn Python>, PortError>;
}
