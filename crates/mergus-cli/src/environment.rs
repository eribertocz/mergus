//! The environment `--env` selects (MG-REQ-1206.3): `prod` by default, or one that
//! `project.toml` declares.

use mergus_project::{Configuration, read_configuration};

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::project;
use crate::run::Ports;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// The `MG-1201` diagnostic when the project does not declare the environment `ports.env`,
/// naming the closest declared one; `None` when it does, or when the project cannot be found
/// or its configuration is invalid, which the command itself reports.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when a directory cannot be read.
pub(crate) fn undeclared(ports: &Ports<'_>) -> Result<Option<Diagnostic>, CliError> {
    let root = match project::find(ports.environment, ports.files) {
        Ok(root) => root,
        Err(CliError::ProjectNotFound { .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let Ok(configuration) = read_configuration(ports.files, &root) else {
        return Ok(None);
    };
    Ok(configuration
        .for_environment(ports.env)
        .err()
        .map(|error| Diagnostic::of_code(UNDECLARED, error.to_string())))
}

/// `configuration` as the environment of `ports` sees it, which was checked before the command
/// started (MG-REQ-1206.3).
///
/// # Errors
///
/// Fails when the project does not declare that environment.
pub(crate) fn of_environment(
    ports: &Ports<'_>,
    configuration: &Configuration,
) -> Result<Configuration, CliError> {
    configuration
        .for_environment(ports.env)
        .map_err(|error| CliError::Internal(error.to_string()))
}
