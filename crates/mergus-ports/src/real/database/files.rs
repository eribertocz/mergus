//! The connection source files are read through (MG-REQ-0454): in memory, its external
//! access limited to one location and its configuration locked.

use std::path::Path;

use duckdb::{Config, Connection};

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
