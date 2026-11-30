//! The errors of the bridge to Menura.

use mergus_contracts::names::{MENURA_PROGRAM, MENURA_VERSION};

/// The code of a missing Menura program or one of another version than the pin
/// (MG-REQ-0299.4).
const WRONG_VERSION: &str = "MG-0206";

/// The code of a Menura command that printed no document Mergus can use (MG-REQ-0299.5).
const COMMAND_FAILED: &str = "MG-0207";

/// Why Menura could not be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MenuraError {
    /// The program `menura` is not on `PATH` (MG-REQ-0299.4).
    #[error(
        "the program `{MENURA_PROGRAM}` is not on PATH, and Mergus is pinned to Menura \
         {MENURA_VERSION}: install it with `{install}`"
    )]
    Missing {
        /// The command that installs the pinned release (MG-REQ-0299.3).
        install: String,
    },
    /// The program has another major version than the pin, or is older than the pin
    /// (MG-REQ-0299.4).
    #[error(
        "Menura {found} is on PATH, but Mergus is pinned to Menura {MENURA_VERSION}: it needs \
         the same major version, not older than the pin"
    )]
    Version {
        /// The version the program gave.
        found: String,
    },
    /// The command printed a compile error, exited with status 2, or printed no valid document
    /// of the contract it prints (MG-REQ-0299.5).
    #[error("`{MENURA_PROGRAM} {command}` failed: {message}")]
    Command {
        /// The command, such as `migrate`.
        command: String,
        /// Menura's message: the messages of the compile error, or its standard error.
        message: String,
    },
}

impl MenuraError {
    /// Returns the `MG-####` code of the error: `MG-0206` for a missing program or a version
    /// that does not match the pin, `MG-0207` for a failed command. Both exit with code 1.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing { .. } | Self::Version { .. } => WRONG_VERSION,
            Self::Command { .. } => COMMAND_FAILED,
        }
    }
}
