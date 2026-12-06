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
/// `cargo install --locked --git https://github.com/eribertocz/menura --tag v1.3.0 menura-cli`.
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
    /// `menura validate --model <path> --catalog-schema <path>`, which prints
    /// `menura.validation_report`. It takes no `catalog_state` (MG-REQ-0230.1).
    Validate {
        /// The Ossie model file.
        model: &'a Path,
        /// The candidate `catalog_schema` file.
        catalog_schema: &'a Path,
    },
    /// `menura integrity-checks --model <path> --catalog-schema <path> --dialect duckdb`, which
    /// prints `menura.integrity_checks`.
    IntegrityChecks {
        /// The Ossie model file.
        model: &'a Path,
        /// The `catalog_schema` file.
        catalog_schema: &'a Path,
    },
}

/// The dialect of the integrity checks: Mergus runs them with DuckDB (MG-REQ-0230.2).
const DIALECT: &str = "duckdb";

impl Command<'_> {
    /// The subcommand, as Menura spells it.
    fn name(self) -> &'static str {
        match self {
            Self::Migrate { .. } => "migrate",
            Self::Validate { .. } => "validate",
            Self::IntegrityChecks { .. } => "integrity-checks",
        }
    }

    /// The arguments after the program name, flags in the form `--flag <value>`; no
    /// `--load-options`, so every load option takes Menura's default (MG-REQ-0230.3).
    fn args(self) -> Vec<String> {
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let mut args = vec![self.name().to_owned()];
        match self {
            Self::Migrate { model } => {
                args.extend(["--model".to_owned(), path(model)]);
            }
            Self::Validate {
                model,
                catalog_schema,
            } => {
                args.extend(["--model".to_owned(), path(model)]);
                args.extend(["--catalog-schema".to_owned(), path(catalog_schema)]);
            }
            Self::IntegrityChecks {
                model,
                catalog_schema,
            } => {
                args.extend(["--model".to_owned(), path(model)]);
                args.extend(["--catalog-schema".to_owned(), path(catalog_schema)]);
                args.extend(["--dialect".to_owned(), DIALECT.to_owned()]);
            }
        }
        args
    }

    /// The document the command prints.
    fn document(self) -> Document {
        match self {
            Self::Migrate { .. } => Document::MigrationReport,
            Self::Validate { .. } => Document::ValidationReport,
            Self::IntegrityChecks { .. } => Document::IntegrityChecks,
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Command;

    /// MG-REQ-0230.1, .2: the three commands, and no other, spelled exactly.
    #[test]
    fn mg_req_0230_three_command_lines() {
        let model = Path::new("ossie/abc.yaml");
        let schema = Path::new("schema.json");
        let lines: Vec<String> = [
            Command::Migrate { model },
            Command::Validate {
                model,
                catalog_schema: schema,
            },
            Command::IntegrityChecks {
                model,
                catalog_schema: schema,
            },
        ]
        .into_iter()
        .map(|command| format!("menura {}", command.args().join(" ")))
        .collect();
        assert_eq!(
            lines,
            [
                "menura migrate --model ossie/abc.yaml",
                "menura validate --model ossie/abc.yaml --catalog-schema schema.json",
                "menura integrity-checks --model ossie/abc.yaml --catalog-schema schema.json \
                 --dialect duckdb",
            ]
        );
    }
}
