//! The size of the files of a table at a snapshot, read from the DuckLake metadata, never
//! from the data (MG-REQ-0718.2).

use mergus_adapter::{AdapterError, FileSizes, VersionRef};
use mergus_ports::{DatabaseConnection, SqlValue};

use crate::error::port;
use crate::snapshots::{self, snapshot_id};
use crate::{DuckLakeAdapter, DuckLakeError, sql};

impl FileSizes for DuckLakeAdapter {
    /// Fails with [`AdapterError::VersionUnavailable`] when `version` is not a snapshot of
    /// the catalog; otherwise as [`file_bytes`].
    fn file_bytes(&self, table: &str, version: &VersionRef) -> Result<u64, AdapterError> {
        let unavailable = || AdapterError::VersionUnavailable {
            table: table.to_owned(),
            version: version.clone(),
        };
        let Some(id) = snapshot_id(version) else {
            return Err(unavailable());
        };
        if !self.exists(version)? {
            return Err(unavailable());
        }
        file_bytes(self.connection().as_mut(), self.alias_name(), table, id)
    }
}

/// Returns the bytes of the data files and the delete files DuckLake lists for `table` at
/// `snapshot`, in the catalog attached to `connection` as `alias`: a reader of the table
/// reads both. A table the catalog does not hold counts 0. A reader that attached the
/// catalog read-only measures it without an adapter.
///
/// # Errors
///
/// Returns [`AdapterError::Storage`] when the metadata cannot be read.
pub fn file_bytes(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    table: &str,
    snapshot: i64,
) -> Result<u64, AdapterError> {
    let alias = SqlValue::Text(alias.to_owned());
    let name = SqlValue::Text(table.to_owned());
    let found = connection
        .query_arrow(sql::TABLE_EXISTS, &[alias.clone(), name.clone()])
        .map_err(port)?;
    if snapshots::single_int(&found, sql::TABLE_EXISTS)?.unwrap_or(0) == 0 {
        return Ok(0);
    }
    let params = [alias, name, SqlValue::Integer(snapshot)];
    let rows = connection
        .query_arrow(sql::FILE_BYTES, &params)
        .map_err(port)?;
    let bytes = snapshots::single_int(&rows, sql::FILE_BYTES)?.unwrap_or(0);
    u64::try_from(bytes)
        .map_err(|_| DuckLakeError::UnexpectedRows(sql::FILE_BYTES.to_owned()).into())
}
