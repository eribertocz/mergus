//! The environment `--env` selects (MG-REQ-1206.3): `prod` by default, or one that
//! `project.toml` declares.

use std::path::{Path, PathBuf};

use mergus_contracts::hash::sha256_hex;
use mergus_ports::PortError;
use mergus_project::{Configuration, UndeclaredEnvironment, is_dev, read_configuration};

use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::ports::Ports;
use crate::commands::project;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// The configuration of the project at `root` seen from the environment `ports.env`: its own
/// gold (MG-REQ-1206.2) and, for a `dev-*` one, its own raw and registry of loads in
/// the user cache directory in place of the project's (MG-REQ-1205.1). The ops tables, the
/// journals and the audit log are the project's: their settings come from `configuration`.
///
/// # Errors
///
/// Fails with [`UndeclaredEnvironment`] when the project does not declare the environment.
pub fn seen(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<Configuration, UndeclaredEnvironment> {
    let seen = configuration.for_environment(ports.env)?;
    if !is_dev(ports.env) {
        return Ok(seen);
    }
    Ok(seen.with_own_raw(own_raw(ports, root).as_deref()))
}

/// The directory of raw and the registry of loads of the `dev-*` environment of `ports`: `mergus/dev/<h>/<name>/`
/// under the user cache directory, `<h>` the first 16 characters of the SHA-256 of the absolute
/// path of `root` (MG-REQ-1205.1); `None` without a cache directory.
fn own_raw(ports: &Ports<'_>, root: &Path) -> Option<PathBuf> {
    let hash = sha256_hex(root.as_os_str().as_encoded_bytes());
    let cache = ports.environment.cache_dir()?;
    let project = cache.join("mergus").join("dev").join(hash.get(..16)?);
    Some(project.join(ports.env))
}

/// Makes the directory of raw and the registry of loads of a `dev-*` environment ready for a run: only the
/// running user can read it, and when one of the two catalogs is missing the other goes too,
/// so that every table loads again from the start (MG-REQ-1205.1). Another environment has
/// none.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the directory cannot be made or emptied.
pub fn prepare_own_raw(ports: &Ports<'_>, root: &Path) -> Result<(), CliError> {
    if !is_dev(ports.env) {
        return Ok(());
    }
    let Some(directory) = own_raw(ports, root) else {
        return Ok(());
    };
    let failed = |error: PortError| CliError::Unreadable(error.to_string());
    let zones = ["raw", "ops"].map(|zone| directory.join(zone));
    let mut whole = true;
    for zone in &zones {
        let catalog = zone.join("catalog.ducklake");
        whole &= ports.files.exists(&catalog).map_err(failed)?;
    }
    if !whole {
        for zone in &zones {
            if ports.files.exists(zone).map_err(failed)? {
                ports.files.remove_dir_all(zone).map_err(failed)?;
            }
        }
    }
    for private in std::iter::once(&directory).chain(&zones) {
        ports.files.create_private_dir(private).map_err(failed)?;
    }
    Ok(())
}

/// The `MG-1201` diagnostic when the project does not declare the environment `ports.env`,
/// naming the closest declared one; `None` when it does, or when the project cannot be found
/// or its configuration is invalid, which the command itself reports.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when a directory cannot be read.
pub fn undeclared(ports: &Ports<'_>) -> Result<Option<Diagnostic>, CliError> {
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
pub fn of_environment(
    ports: &Ports<'_>,
    configuration: &Configuration,
) -> Result<Configuration, CliError> {
    configuration
        .for_environment(ports.env)
        .map_err(|error| CliError::Internal(error.to_string()))
}
