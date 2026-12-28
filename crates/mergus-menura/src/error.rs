//! The errors of the bridge to Menura.

use mergus_contracts::names::{MENURA_PROGRAM, MENURA_REPOSITORY, MENURA_VERSION};
use mergus_contracts::{Text, Told, displayed, text};

/// The code of a Menura program that the person names and Mergus cannot use: a missing one, or one
/// of a version it does not accept (MG-REQ-0299.4, MG-REQ-0221.1).
const WRONG_VERSION: &str = "MG-0206";

/// The code of a Menura command that printed no document Mergus can use (MG-REQ-0299.5).
const COMMAND_FAILED: &str = "MG-0207";

/// The code of a project with metrics and a machine without Menura (MG-REQ-0221.5).
const NOT_FOUND: &str = "MG-0215";

/// The code of an archive of Menura that is not the one of its release (MG-REQ-0221.3).
const DIFFERS: &str = "MG-0216";

/// The code of a Menura that the cache cannot hold (MG-REQ-0221.3).
const NOT_KEPT: &str = "MG-0217";

/// Why Menura could not be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MenuraError {
    /// The program is not there (MG-REQ-0299.4, MG-REQ-0221.1).
    Missing {
        /// The program.
        program: Text,
    },
    /// The program has another major version than the pin, or is older than the pin
    /// (MG-REQ-0299.4).
    Version {
        /// The program.
        program: String,
        /// The version the program gave.
        found: String,
    },
    /// No program was found, and it could not be downloaded (MG-REQ-0221.5).
    NotFound {
        /// Why there is none, with the host that could not be reached.
        cause: Text,
    },
    /// The archive is not the one of the release, by its SHA-256 (MG-REQ-0221.3).
    Differs {
        /// The address it was downloaded from, or its file in the cache.
        file: String,
        /// Its SHA-256.
        found: String,
        /// The SHA-256 recorded in Mergus.
        expected: String,
    },
    /// The archive, or the program in it, cannot be kept in the cache (MG-REQ-0221.3).
    NotKept {
        /// The folder of the cache.
        folder: String,
        /// What failed.
        reason: Text,
    },
    /// The model does not compile: the messages of the compile error (MG-REQ-0299.5).
    Compile {
        /// The command, such as `migrate`.
        command: String,
        /// The messages of the compile error.
        message: Text,
    },
    /// The command exited with status 2, or printed no valid document of the contract it prints
    /// (MG-REQ-0299.5).
    Command {
        /// The command, such as `migrate`.
        command: String,
        /// Its standard error, or what its output lacks.
        message: Text,
    },
}

impl MenuraError {
    /// Returns the `MG-####` code of the error. Each exits with code 1.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing { .. } | Self::Version { .. } => WRONG_VERSION,
            Self::NotFound { .. } => NOT_FOUND,
            Self::Differs { .. } => DIFFERS,
            Self::NotKept { .. } => NOT_KEPT,
            Self::Compile { .. } | Self::Command { .. } => COMMAND_FAILED,
        }
    }
}

impl Told for MenuraError {
    fn text(&self) -> Text {
        match self {
            Self::Missing { program } => {
                text!("menura-missing", program, menura_version = MENURA_VERSION)
            }
            Self::Version { program, found } => text!(
                "menura-version",
                program,
                found,
                menura_version = MENURA_VERSION
            ),
            Self::NotFound { cause } => text!(
                "menura-not-found",
                menura_version = MENURA_VERSION,
                cause,
                menura_program = MENURA_PROGRAM,
                menura_repository = MENURA_REPOSITORY
            ),
            Self::Differs {
                file,
                found,
                expected,
            } => text!(
                "menura-differs",
                file,
                menura_version = MENURA_VERSION,
                found,
                expected
            ),
            Self::NotKept { folder, reason } => text!(
                "menura-not-kept",
                menura_version = MENURA_VERSION,
                folder,
                reason
            ),
            Self::Compile { command, message } => text!(
                "menura-compile",
                menura_program = MENURA_PROGRAM,
                command,
                message
            ),
            Self::Command { command, message } => text!(
                "menura-command",
                menura_program = MENURA_PROGRAM,
                command,
                message
            ),
        }
    }
}

displayed!(MenuraError);
