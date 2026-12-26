//! The `Process` port: child processes.

use std::path::PathBuf;

use crate::{Environment, PortError};

/// The variables a program that needs nothing of the person's own configuration gets, when they
/// are set: Menura, as the Python of a model (MG-REQ-1003.1, MG-REQ-1067).
const PASSED: [&str; 8] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "TZ",
    "SYSTEMROOT",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_ARCHITEW6432",
    "VIRTUAL_ENV",
];

/// The variables of `environment` that a program with no need of the person's own configuration
/// gets, and no other (MG-REQ-1067): the `env` of a [`ProcessCommand`] with `clear_env`.
#[must_use]
pub fn passed_variables(environment: &dyn Environment) -> Vec<(String, String)> {
    let passed = PASSED.iter();
    passed
        .filter_map(|name| Some(((*name).to_owned(), environment.var(name)?)))
        .collect()
}

/// A child process to run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessCommand {
    /// The program, found on the search path when it is not a path.
    pub program: String,
    /// The arguments.
    pub args: Vec<String>,
    /// The working directory, or `None` for the current one.
    pub current_dir: Option<PathBuf>,
    /// Environment variables set for the child, in order; a later one replaces an earlier one
    /// of the same name. With `clear_env`, they are the child's whole environment; without
    /// it, they are set over the variables the child inherits from this process.
    pub env: Vec<(String, String)>,
    /// When `true`, the child inherits no variable from this process and starts with only
    /// `env`; when `false`, it inherits them all, those with a secret among them, then `env` is
    /// set over them: no program but Mergus itself is started so (MG-REQ-1067).
    pub clear_env: bool,
}

/// What a finished child process returned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessOutput {
    /// The exit code, or `None` when a signal ended the process.
    pub code: Option<i32>,
    /// What it wrote to standard output.
    pub stdout: Vec<u8>,
    /// What it wrote to standard error.
    pub stderr: Vec<u8>,
}

/// Child processes.
pub trait Process: Send + Sync {
    /// Runs `command` to completion and returns its output.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the program does not exist, and with
    /// a [`PortError`] of its kind when it cannot be started.
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError>;

    /// Checks that this machine can confine the child of a Polars model, without starting it
    /// (MG-REQ-0688.5). The default cannot: an implementation says so only when it knows.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Unconfined`], naming the mechanism the machine lacks.
    fn confinement(&self) -> Result<(), PortError> {
        Err(PortError::Unconfined(
            "these processes cannot be confined".to_owned(),
        ))
    }
}
