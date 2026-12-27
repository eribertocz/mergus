//! The `Environment` port: command-line arguments, current directory, environment variables,
//! the user configuration and cache directories, and the host name.

use std::path::PathBuf;

use crate::PortError;

/// Command-line arguments, current directory, environment variables, the user configuration
/// and cache directories, and the host name.
pub trait Environment: Send + Sync {
    /// Returns the command-line arguments after the program name, in order. An argument that
    /// is not valid Unicode has each invalid sequence replaced by `U+FFFD`.
    fn args(&self) -> Vec<String>;

    /// Returns the current directory.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the current directory does not exist, and with
    /// a [`PortError`] of its kind when it cannot be known.
    fn current_dir(&self) -> Result<PathBuf, PortError>;

    /// Returns the value of the environment variable `name`, or `None` when it is not set or
    /// is not valid Unicode.
    fn var(&self, name: &str) -> Option<String>;

    /// Returns the name of every environment variable that [`Self::var`] gives a value of, in the
    /// order of the names.
    fn names(&self) -> Vec<String>;

    /// Returns the user configuration directory, or `None` when there is none.
    fn config_dir(&self) -> Option<PathBuf>;

    /// Returns the user cache directory, or `None` when there is none.
    fn cache_dir(&self) -> Option<PathBuf>;

    /// Returns the account the operating system reports for the process, read from the
    /// system and never from an environment variable (MG-REQ-1108.1): on Unix the user name
    /// of the effective user id in the system's user database, or `uid:<number>` when it has
    /// none; on Windows `sid:<sid>`, the SID of the process token in string form.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the system cannot say: on Windows, when the SID
    /// of the process token cannot be read. On Unix it never fails.
    fn account(&self) -> Result<String, PortError>;

    /// Returns the host name the operating system reports, or `None` when it reports none or
    /// an empty one (MG-REQ-1055.1). A name that is not valid Unicode has each invalid
    /// sequence replaced by `U+FFFD`.
    fn host_name(&self) -> Option<String>;

    /// Returns the display language of the user on Windows, such as `es-PE`, or `None` when it
    /// is not known; a variable names it on the other systems (MG-REQ-1319.1).
    fn display_language(&self) -> Option<String>;
}
