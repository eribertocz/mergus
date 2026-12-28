//! The environment `--env` selects (MG-REQ-1206.3): `prod` by default, or one that
//! `project.toml` declares.

use mergus_project::read_configuration;

use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Told};

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// The `MG-1201` diagnostic when the project does not declare the environment `ports.env`,
/// naming the closest declared one; `None` when it does, or when the project cannot be found
/// or its configuration is invalid, which the command itself reports.
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when a directory cannot be read.
pub(crate) fn undeclared(ports: &Ports<'_>) -> Result<Option<Diagnostic>, CommandError> {
    let root = match project::find(ports.environment, ports.files) {
        Ok(root) => root,
        Err(CommandError::ProjectNotFound { .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let Ok(configuration) = read_configuration(ports.files, &root) else {
        return Ok(None);
    };
    Ok(configuration
        .for_environment(ports.env)
        .err()
        .map(|error| Diagnostic::of_code(UNDECLARED, error.text())))
}
