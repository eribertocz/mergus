//! The managed environment of the Polars steps: the one of a version of Mergus, kept in the cache
//! and shared by every project (MG-REQ-0681).

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::{
    CancelToken, Clock, EntryKind, FileLock, FileSystem, Message, PortError, PythonInstallError,
    PythonInstaller, PythonVersions, message,
};

/// The file written last in an environment: without it, its creation was interrupted.
const COMPLETE: &str = "complete";

/// The lock of the directory of the environments, so that two commands never create the same
/// one at once.
const LOCK: &str = ".lock";

/// How often a command that waits for [`LOCK`] tries again.
const LOCK_POLL: Duration = Duration::from_millis(200);

/// Why no Python can run the Polars steps.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PythonError {
    /// The managed environment could not be created (MG-REQ-0681.5).
    NotCreated {
        /// The cache directory.
        cache: String,
        /// What failed, with the host or the file.
        error: PythonInstallError,
    },
    /// There is no directory to create the managed environment in.
    NoCache,
    /// A command that only reads found no managed environment it can use.
    NotInstalled(String),
    /// The configured interpreter has another `polars` (MG-REQ-0682).
    Mismatch {
        /// The interpreter.
        interpreter: String,
        /// The version of its `polars`.
        found: String,
        /// The version of Mergus.
        version: String,
        /// The version recorded in the binary.
        recorded: String,
    },
    /// The configured interpreter does not exist, cannot run or cannot import `polars`
    /// (MG-REQ-0617.4).
    Unusable {
        /// The interpreter.
        interpreter: String,
        /// What it, or the system, said.
        detail: Text,
        /// The version recorded in the binary.
        recorded: String,
    },
}

impl PythonError {
    /// The `MG-06xx` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotCreated { .. } | Self::NoCache | Self::NotInstalled(_) => "MG-0642",
            Self::Mismatch { .. } => "MG-0643",
            Self::Unusable { .. } => "MG-0629",
        }
    }
}

impl Told for PythonError {
    fn text(&self) -> Text {
        match self {
            Self::NotCreated { cache, error } => text!(
                "engine-polars-not-created",
                cache,
                error = error.message().text::<Text, _>()
            ),
            Self::NoCache => text!("engine-polars-no-cache"),
            Self::NotInstalled(detail) => text!("engine-polars-not-installed", detail),
            Self::Mismatch {
                interpreter,
                found,
                version,
                recorded,
            } => text!(
                "engine-polars-mismatch",
                interpreter,
                found,
                version,
                recorded
            ),
            Self::Unusable {
                interpreter,
                detail,
                recorded,
            } => text!("engine-polars-unusable", interpreter, detail, recorded),
        }
    }
}

displayed!(PythonError);

/// The managed environment of one version of Mergus, whether or not it exists.
pub struct Managed<'p> {
    /// The files of the computer.
    pub files: &'p dyn FileSystem,
    /// What creates and asks environments.
    pub python: &'p dyn PythonInstaller,
    /// The clock of a command that waits for another.
    pub clock: &'p dyn Clock,
    /// The token that ends the wait.
    pub cancel: &'p CancelToken,
    /// The version of Mergus.
    pub version: &'p str,
    /// The directory `[cache] location` sets, else `mergus/` under the user cache directory
    /// (MG-REQ-1550.2).
    pub cache: PathBuf,
}

impl Managed<'_> {
    /// Its directory.
    #[must_use]
    pub fn directory(&self) -> PathBuf {
        self.environments().join(self.version)
    }

    /// Its interpreter.
    #[must_use]
    pub fn interpreter(&self) -> PathBuf {
        self.python.interpreter(&self.directory())
    }

    /// The directory of the environments of every version.
    fn environments(&self) -> PathBuf {
        self.cache.join("python")
    }

    /// The directory of the downloaded `uv`.
    fn uv(&self) -> PathBuf {
        self.cache.join("uv")
    }

    fn failed(&self, error: PythonInstallError) -> PythonError {
        PythonError::NotCreated {
            cache: self.cache.display().to_string(),
            error,
        }
    }

    fn unwritable(&self, path: &Path, error: &PortError) -> PythonError {
        self.failed(PythonInstallError::Unwritable {
            path: path.to_path_buf(),
            detail: error.message().into(),
        })
    }

    /// The versions that it reports to a child of the environment `env`; `None` when it is missing
    /// or incomplete.
    #[must_use]
    pub fn versions(&self, env: &[(String, String)]) -> Option<PythonVersions> {
        if !self
            .files
            .exists(&self.directory().join(COMPLETE))
            .unwrap_or(false)
        {
            return None;
        }
        self.python.versions(&self.interpreter(), env).ok()
    }

    /// Whether it is complete and has the recorded versions.
    #[must_use]
    pub fn is_right(&self, env: &[(String, String)]) -> bool {
        self.versions(env)
            .is_some_and(|found| found == self.python.recorded())
    }

    /// Creates it unless it is right (MG-REQ-0681.4). A failure leaves nothing that could be taken
    /// for an environment.
    ///
    /// # Errors
    ///
    /// Fails with [`PythonError::NotCreated`].
    pub fn install(&self, env: &[(String, String)]) -> Result<(), PythonError> {
        if self.is_right(env) {
            return Ok(());
        }
        let (environments, directory) = (self.environments(), self.directory());
        self.files
            .create_dir_all(&environments)
            .map_err(|error| self.unwritable(&environments, &error))?;
        let _lock = self.lock()?;
        // Another command may have created it while this one waited.
        if self.is_right(env) {
            return Ok(());
        }
        delete(self.files, &directory).map_err(|error| self.unwritable(&directory, &error))?;
        if let Err(error) = self.create(env) {
            // The error to report is the first one; without its last file, what is left is not
            // used and the next command deletes it.
            delete(self.files, &directory).ok();
            return Err(error);
        }
        self.remove_older();
        Ok(())
    }

    /// Creates it, checks it and marks it as complete.
    fn create(&self, env: &[(String, String)]) -> Result<(), PythonError> {
        let directory = self.directory();
        self.python
            .install(&directory, &self.uv())
            .map_err(|error| self.failed(error))?;
        let failed = |detail: Message| self.failed(PythonInstallError::Failed(detail));
        let found = self.python.versions(&self.interpreter(), env);
        let found = found.map_err(|error| {
            failed(message!(
                "engine-polars-new-environment",
                error = error.message()
            ))
        })?;
        let recorded = self.python.recorded();
        if found != recorded {
            return Err(failed(message!(
                "engine-polars-new-versions",
                python = &found.python,
                polars = &found.polars,
                recorded_python = &recorded.python,
                recorded_polars = &recorded.polars
            )));
        }
        let complete = directory.join(COMPLETE);
        self.files
            .write(&complete, b"")
            .map_err(|error| self.unwritable(&complete, &error))
    }

    /// Takes the lock of the environments, waiting for the command that holds it until Ctrl-C.
    fn lock(&self) -> Result<FileLock, PythonError> {
        let path = self.environments().join(LOCK);
        loop {
            match self.files.lock(&path) {
                Ok(Some(lock)) => return Ok(lock),
                Ok(None) if self.cancel.is_cancelled() => {
                    let detail = message!("engine-polars-cancelled-waiting");
                    return Err(self.failed(PythonInstallError::Failed(detail)));
                }
                Ok(None) => self.clock.sleep(LOCK_POLL),
                Err(error) => return Err(self.unwritable(&path, &error)),
            }
        }
    }

    /// Removes the environments of older versions of Mergus (MG-REQ-0681.6). One that cannot be
    /// removed, such as one in use on Windows, waits for the next creation: the new environment
    /// works without its removal.
    fn remove_older(&self) {
        let Some(own) = release(self.version) else {
            return;
        };
        for entry in self
            .files
            .list_dir(&self.environments())
            .unwrap_or_default()
        {
            let version = entry.file_name().and_then(|name| release(name.to_str()?));
            if version.is_some_and(|version| version < own) {
                delete(self.files, &entry).ok();
            }
        }
    }

    /// Deletes it and the downloaded `uv` (MG-REQ-0683.3).
    ///
    /// # Errors
    ///
    /// Fails with [`RemoveError::NotCreated`] when its lock cannot be taken, and with
    /// [`RemoveError::Unwritable`], which names the path that cannot be written.
    pub fn remove(&self) -> Result<(), RemoveError> {
        let found = [self.directory(), self.uv()].into_iter();
        let found: Vec<PathBuf> = found
            .filter(|path| self.files.exists(path).unwrap_or(true))
            .collect();
        if found.is_empty() {
            return Ok(());
        }
        let environments = self.environments();
        self.files
            .create_dir_all(&environments)
            .map_err(|error| RemoveError::Unwritable(environments.clone(), error))?;
        let _lock = self.lock().map_err(RemoveError::NotCreated)?;
        for path in found {
            delete(self.files, &path).map_err(|error| RemoveError::Unwritable(path, error))?;
        }
        Ok(())
    }

    /// The bytes that it takes; what cannot be read counts as 0.
    #[must_use]
    pub fn size(&self) -> u64 {
        size(self.files, &self.directory())
    }
}

/// Why the managed environment was not removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoveError {
    /// The lock of the environments could not be taken.
    NotCreated(PythonError),
    /// The path cannot be written.
    Unwritable(PathBuf, PortError),
}

/// The three numbers of the version `text`; `None` when it is not one.
fn release(text: &str) -> Option<[u64; 3]> {
    let numbers: Vec<u64> = text
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    numbers.try_into().ok()
}

/// Deletes the directory `path`; one that does not exist is deleted already.
fn delete(files: &dyn FileSystem, path: &Path) -> Result<(), PortError> {
    match files.remove_dir_all(path) {
        Err(PortError::NotFound(_)) => Ok(()),
        done => done,
    }
}

/// The bytes of the files under `path`, following no link; what cannot be read counts as 0.
fn size(files: &dyn FileSystem, path: &Path) -> u64 {
    match files.entry(path) {
        Ok(entry) if entry.kind == EntryKind::Directory => files
            .list_dir(path)
            .unwrap_or_default()
            .iter()
            .map(|entry| size(files, entry))
            .fold(0, u64::saturating_add),
        Ok(entry) => entry.size,
        Err(_) => 0,
    }
}
