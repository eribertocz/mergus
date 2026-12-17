//! The connection source files are read through (MG-REQ-0454): in memory, its external
//! access limited to one location and its configuration locked; and a database file opened
//! read-only.

use std::path::Path;

use duckdb::{AccessMode, Config, Connection};

use super::failed;
use crate::PortError;

/// Opens an in-memory connection with `config`, then sets `allowed_directories` to
/// `location`, turns external access off and locks the configuration, so that no statement
/// reads a file outside `location` or lifts the limit.
pub(super) fn limited(config: Config, location: &Path) -> Result<Connection, PortError> {
    let directory = location.to_str().ok_or_else(|| {
        PortError::Failed(format!(
            "the location `{}` is not valid Unicode",
            location.display()
        ))
    })?;
    let directory = format!("{}/", directory.trim_end_matches('/'));
    let connection = Connection::open_in_memory_with_flags(config).map_err(failed)?;
    connection
        .execute("SET allowed_directories = [?]", [directory.as_str()])
        .map_err(failed)?;
    connection
        .execute_batch("SET enable_external_access = false; SET lock_configuration = true")
        .map_err(failed)?;
    Ok(connection)
}

/// Opens the database file at `path` read-only with `config`, never creating it.
pub(super) fn read_only(config: Config, path: &Path) -> Result<Connection, PortError> {
    let shown = path.display().to_string();
    if !path
        .try_exists()
        .map_err(|error| PortError::Failed(error.to_string()))?
    {
        return Err(PortError::NotFound(shown));
    }
    let config = config.access_mode(AccessMode::ReadOnly).map_err(failed)?;
    Connection::open_with_flags(path, config).map_err(|error| {
        let message = error.to_string();
        // DuckDB refuses a file whose lock another process holds.
        if message.contains("Could not set lock") || message.contains("Conflicting lock") {
            PortError::Conflict(shown)
        } else {
            failed(error)
        }
    })
}
