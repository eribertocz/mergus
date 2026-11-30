//! The one place where the Menura commands are spelled (MG-REQ-0230.2), and how they run
//! through the `Process` port (MG-REQ-0230, MG-REQ-0299.3).

use std::path::Path;

use mergus_contracts::names::{MENURA_PROGRAM, MENURA_VERSION};
use mergus_ports::{Environment, PortError, Process, ProcessCommand};
use serde_json::Value;

use crate::{Document, MenuraError, read_output};

/// The Git repository Menura is installed from (MG-REQ-0299.3).
const REPOSITORY: &str = "https://github.com/eribertocz/menura";

/// The crate that holds the program `menura` (MG-REQ-0299.3).
const CLI_CRATE: &str = "menura-cli";

/// Returns the command that installs the pinned release from its source (MG-REQ-0299.3):
/// `cargo install --locked --git https://github.com/eribertocz/menura --tag v1.2.0 menura-cli`.
#[must_use]
pub fn install_command() -> String {
    format!("cargo install --locked --git {REPOSITORY} --tag v{MENURA_VERSION} {CLI_CRATE}")
}

/// A Menura command of the pinned release (MG-REQ-0230.1).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Command<'a> {
    /// `menura migrate --model <path>`, which prints `menura.migration_report`.
    Migrate {
        /// The Ossie model file.
        model: &'a Path,
    },
}

impl Command<'_> {
    /// The subcommand, as Menura spells it.
    fn name(self) -> &'static str {
        match self {
            Self::Migrate { .. } => "migrate",
        }
    }

    /// The arguments after the program name.
    fn args(self) -> Vec<String> {
        match self {
            Self::Migrate { model } => vec![
                self.name().to_owned(),
                "--model".to_owned(),
                model.to_string_lossy().into_owned(),
            ],
        }
    }

    /// The document the command prints.
    fn document(self) -> Document {
        match self {
            Self::Migrate { .. } => Document::MigrationReport,
        }
    }
}

/// Runs `command` with the program `menura` found on the `PATH` read through `environment`,
/// and reads the document it prints.
///
/// # Errors
///
/// Fails with [`MenuraError::Missing`] when the program is not found, and as
/// [`read_output`] fails otherwise.
pub(crate) fn run(
    process: &dyn Process,
    environment: &dyn Environment,
    command: Command<'_>,
) -> Result<Value, MenuraError> {
    let child = ProcessCommand {
        program: MENURA_PROGRAM.to_owned(),
        args: command.args(),
        current_dir: None,
        env: environment
            .var("PATH")
            .map(|path| ("PATH".to_owned(), path))
            .into_iter()
            .collect(),
        clear_env: false,
    };
    let output = process.run(&child).map_err(|error| match error {
        PortError::NotFound(_) => MenuraError::Missing {
            install: install_command(),
        },
        other => MenuraError::Command {
            command: command.name().to_owned(),
            message: other.to_string(),
        },
    })?;
    read_output(command.document(), command.name(), &output)
}
