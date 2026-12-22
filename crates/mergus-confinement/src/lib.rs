//! Start a child process confined by the operating system.
//!
//! [`spawn`] starts a [`Command`] whose child opens no network connection, starts no other
//! process, writes only in its working directory and reads only that directory, the
//! directories of [`Command::read`] and what the system gives every program to start
//! (MG-REQ-0688). It needs no administrator right. It never starts a child it could not
//! confine: [`ConfinementError::Missing`] names the mechanism this machine lacks, and
//! [`check`] finds the same before any child is needed (MG-REQ-0688.5).
//!
//! | System | Mechanism |
//! |---|---|
//! | Linux | Landlock for files, seccomp for the network and new processes |
//! | macOS | `sandbox-exec` |
//! | Windows | An AppContainer with no capability, and the policy that forbids child processes |

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0130, MG-REQ-0688: this crate starts processes for the real `Python` port"
)]

mod child;
#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "MG-REQ-0170: calls the kernel between fork and exec"
)]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "MG-REQ-0170: calls the Windows API to create the AppContainer"
)]
mod windows;

use std::io;
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
use unsupported as system;
#[cfg(windows)]
use windows as system;

pub use child::{ConfinedChild, Pipes};

/// A program to start confined.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// The program, as an absolute path in one of the directories of `read`.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
    /// Its whole environment: it inherits no variable.
    pub env: Vec<(String, String)>,
    /// Its working directory, as an absolute path: the only place it writes. The caller
    /// created it for this child alone and deletes it.
    pub dir: PathBuf,
    /// What else it may read, with everything under it.
    pub read: Vec<ReadPath>,
}

/// A file or directory the child may read, with everything under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadPath {
    /// The absolute path.
    pub path: PathBuf,
    /// Whether Mergus created it, so that its permissions may be changed when the system needs
    /// that for the child to read it (MG-REQ-0688.7).
    pub owned: bool,
}

/// Why a child was not started.
#[derive(Debug, thiserror::Error)]
pub enum ConfinementError {
    /// This machine cannot confine a child (MG-REQ-0688.5).
    #[error("this machine cannot confine a process: {mechanism} is not available ({detail})")]
    Missing {
        /// The mechanism, such as `Landlock`.
        mechanism: &'static str,
        /// What the system answered.
        detail: String,
    },
    /// The child could not read `path`, whose permissions Mergus does not change
    /// (MG-REQ-0688.7).
    #[error("a confined process cannot read `{}`; to allow it, run: {command}", path.display())]
    Unreadable {
        /// The directory.
        path: PathBuf,
        /// The command that lets the child read it.
        command: String,
    },
    /// The program could not be started.
    #[error("`{}` could not be started: {error}", program.display())]
    Start {
        /// The program.
        program: PathBuf,
        /// The system's error.
        error: io::Error,
    },
}

/// Checks that this machine can confine a child, without starting one.
///
/// # Errors
///
/// Fails with [`ConfinementError::Missing`], naming the mechanism.
pub fn check() -> Result<(), ConfinementError> {
    system::check()
}

/// Starts `command` confined, with its standard input, output and error as pipes.
///
/// # Errors
///
/// Fails, with no child started, with [`ConfinementError::Missing`] when the machine cannot
/// confine it, with [`ConfinementError::Unreadable`] when the system needs a permission changed
/// on a directory Mergus did not create, and with [`ConfinementError::Start`] when the program
/// cannot be started.
pub fn spawn(command: &Command) -> Result<ConfinedChild, ConfinementError> {
    system::check()?;
    system::spawn(command)
}
