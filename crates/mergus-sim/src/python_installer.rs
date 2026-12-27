//! A simulated installer of Python environments (MG-REQ-0681): an interpreter is a file of the
//! simulated file system that holds the versions it reports: Python's, a space and that of `polars`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_ports::{
    FileSystem, Message, PortError, Python, PythonInstallError, PythonInstaller, PythonVersions,
};

use crate::SimPython;
use crate::rng::lock;

/// Creates environments on the file system it is given, with no network. The next failure
/// queued with [`SimPythonInstaller::fail`] ends an installation halfway.
pub struct SimPythonInstaller<'a> {
    files: &'a dyn FileSystem,
    recorded: PythonVersions,
    failures: Mutex<VecDeque<PythonInstallError>>,
    installs: Mutex<Vec<PathBuf>>,
    checks: Mutex<Vec<PathBuf>>,
}

impl<'a> SimPythonInstaller<'a> {
    /// The version of Python of an installer given none.
    pub const PYTHON: &'static str = "3.13.0";

    /// The version of `polars` of an installer given none.
    pub const POLARS: &'static str = "2.2.0";

    /// Returns an installer on `files` that has installed nothing.
    #[must_use]
    pub fn new(files: &'a dyn FileSystem) -> Self {
        Self {
            files,
            recorded: PythonVersions {
                python: Self::PYTHON.to_owned(),
                polars: Self::POLARS.to_owned(),
            },
            failures: Mutex::new(VecDeque::new()),
            installs: Mutex::new(Vec::new()),
            checks: Mutex::new(Vec::new()),
        }
    }

    /// Makes the next installation not queued yet fail with `error`, after it has written a
    /// part of the environment.
    pub fn fail(&self, error: PythonInstallError) {
        lock(&self.failures).push_back(error);
    }

    /// Writes at `interpreter` one that reports `versions`.
    ///
    /// # Errors
    ///
    /// Fails when the file system does.
    pub fn place(&self, interpreter: &Path, versions: &PythonVersions) -> Result<(), PortError> {
        let text = format!("{} {}", versions.python, versions.polars);
        if let Some(parent) = interpreter.parent() {
            self.files.create_dir_all(parent)?;
        }
        self.files.write(interpreter, text.as_bytes())
    }

    /// Returns the directory of every installation started so far, in order.
    #[must_use]
    pub fn installs(&self) -> Vec<PathBuf> {
        lock(&self.installs).clone()
    }

    /// Returns every interpreter started to report its versions so far, in order.
    #[must_use]
    pub fn checks(&self) -> Vec<PathBuf> {
        lock(&self.checks).clone()
    }

    /// Creates the directory `path`, or says it cannot be written.
    fn create(&self, path: &Path) -> Result<(), PythonInstallError> {
        self.files
            .create_dir_all(path)
            .map_err(|error| unwritable(path, &error))
    }
}

fn unwritable(path: &Path, error: &PortError) -> PythonInstallError {
    PythonInstallError::Unwritable {
        path: path.to_path_buf(),
        detail: error.to_string().into(),
    }
}

impl PythonInstaller for SimPythonInstaller<'_> {
    fn recorded(&self) -> PythonVersions {
        self.recorded.clone()
    }

    fn interpreter(&self, directory: &Path) -> PathBuf {
        directory.join("bin").join("python")
    }

    fn install(&self, directory: &Path, uv: &Path) -> Result<(), PythonInstallError> {
        lock(&self.installs).push(directory.to_path_buf());
        self.create(uv)?;
        let program = uv.join("uv");
        self.files
            .write(&program, b"uv")
            .map_err(|error| unwritable(&program, &error))?;
        self.create(directory)?;
        if let Some(error) = lock(&self.failures).pop_front() {
            return Err(error);
        }
        let interpreter = self.interpreter(directory);
        self.place(&interpreter, &self.recorded)
            .map_err(|error| unwritable(&interpreter, &error))
    }

    fn versions(
        &self,
        interpreter: &Path,
        _env: &[(String, String)],
    ) -> Result<PythonVersions, PortError> {
        lock(&self.checks).push(interpreter.to_path_buf());
        let bytes = self.files.read(interpreter)?;
        let text = String::from_utf8_lossy(&bytes);
        let (python, polars) = text
            .split_once(' ')
            .ok_or_else(|| PortError::Failed(Message::said("No module named 'polars'")))?;
        Ok(PythonVersions {
            python: python.to_owned(),
            polars: polars.to_owned(),
        })
    }

    fn open(
        &self,
        interpreter: &Path,
        _env: Vec<(String, String)>,
    ) -> Result<Box<dyn Python>, PortError> {
        if !self.files.exists(interpreter)? {
            return Err(PortError::PythonNotFound {
                searched: vec![interpreter.display().to_string()],
            });
        }
        Ok(Box::new(SimPython::new()))
    }
}
