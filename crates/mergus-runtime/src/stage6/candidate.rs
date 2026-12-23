//! The rows of a candidate, read from the work zone, and loaded into a DuckDB connection for
//! its tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::datatypes::SchemaRef;
use arrow::ipc::reader::FileReader;
use mergus_adapter::BatchStream;
use mergus_adapter_ducklake::storage_type;
use mergus_ports::{DatabaseConnection, FileSystem, PortError, ResultColumn};

use crate::{CANDIDATES, RESULT};

/// The rows of one candidate.
pub(super) struct Rows {
    /// Their schema.
    pub(super) schema: SchemaRef,
    /// Their batches.
    pub(super) batches: Vec<RecordBatch>,
}

impl Rows {
    /// The number of rows.
    pub(super) fn count(&self) -> i64 {
        let rows: usize = self.batches.iter().map(RecordBatch::num_rows).sum();
        i64::try_from(rows).unwrap_or(i64::MAX)
    }

    /// The rows as a stream for the gold adapter.
    pub(super) fn stream(&self) -> BatchStream {
        let batches: Vec<_> = self.batches.iter().cloned().map(Ok).collect();
        Box::new(RecordBatchIterator::new(batches, Arc::clone(&self.schema)))
    }

    /// The column names.
    pub(super) fn columns(&self) -> Vec<String> {
        self.schema
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect()
    }
}

/// The result file of the candidate of `fingerprint`, in the project at `root`.
fn result(root: &Path, fingerprint: &str) -> PathBuf {
    CANDIDATES
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
        .join(fingerprint)
        .join(RESULT)
}

/// Reads the rows of the candidate of `fingerprint`.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the file cannot be read or is not Arrow IPC.
pub(super) fn read(
    files: &dyn FileSystem,
    root: &Path,
    fingerprint: &str,
) -> Result<Rows, PortError> {
    read_file(files, &result(root, fingerprint))
}

/// Reads the rows of the result file `path`.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the file cannot be read or is not Arrow IPC.
pub(super) fn read_file(files: &dyn FileSystem, path: &Path) -> Result<Rows, PortError> {
    let failed =
        |reason: String| PortError::Failed(format!("the candidate `{}`: {reason}", path.display()));
    let reader = FileReader::try_new(files.open(path)?, None).map_err(|e| failed(e.to_string()))?;
    let schema = reader.schema();
    let batches = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| failed(e.to_string()))?;
    Ok(Rows { schema, batches })
}

/// The column names of the candidate of `fingerprint`, read from its schema alone.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the file cannot be read or is not Arrow IPC.
pub(super) fn columns(
    files: &dyn FileSystem,
    root: &Path,
    fingerprint: &str,
) -> Result<Vec<String>, PortError> {
    let path = result(root, fingerprint);
    let reader = FileReader::try_new(files.open(&path)?, None).map_err(|error| {
        PortError::Failed(format!("the candidate `{}`: {error}", path.display()))
    })?;
    Ok(reader
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect())
}

/// Creates the table `table` of the main schema of `connection` with the columns of `rows`,
/// in the types the gold adapter stores them as, then appends them.
///
/// # Errors
///
/// Fails with [`PortError::UnsupportedType`] for a column gold does not store exactly, and with the
/// connection's error otherwise.
pub(super) fn load(
    connection: &mut dyn DatabaseConnection,
    table: &str,
    rows: &Rows,
) -> Result<(), PortError> {
    let columns = rows
        .schema
        .fields()
        .iter()
        .map(|field| {
            let data_type = storage_type(field.data_type())
                .ok_or_else(|| PortError::UnsupportedType(field.data_type().to_string()))?;
            Ok(ResultColumn {
                name: field.name().clone(),
                data_type: data_type.to_owned(),
            })
        })
        .collect::<Result<Vec<_>, PortError>>()?;
    connection.create_empty_table(None, table, &columns)?;
    for batch in &rows.batches {
        connection.append_arrow(table, batch)?;
    }
    Ok(())
}
