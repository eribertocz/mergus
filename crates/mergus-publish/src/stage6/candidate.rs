//! The rows of a candidate, read from the work zone, and loaded into a DuckDB connection for
//! its tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::datatypes::SchemaRef;
use arrow::ipc::reader::FileReader;
use mergus_adapter::BatchStream;
use mergus_ports::types::duckdb_type;
use mergus_ports::{DatabaseConnection, FileSystem, PortError, ResultColumn, message};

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
        |reason| PortError::Failed(message!("publish-candidate", path = path.display(), reason));
    let reader = FileReader::try_new(files.open(path)?, None).map_err(failed)?;
    let schema = reader.schema();
    let batches = reader.collect::<Result<Vec<_>, _>>().map_err(failed)?;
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
        PortError::Failed(message!(
            "publish-candidate",
            path = path.display(),
            reason = error
        ))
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
            let data_type = duckdb_type(field.data_type())
                .ok_or_else(|| PortError::UnsupportedType(field.data_type().to_string()))?;
            Ok(ResultColumn {
                name: field.name().clone(),
                data_type: data_type.into(),
            })
        })
        .collect::<Result<Vec<_>, PortError>>()?;
    connection.create_empty_table(None, table, &columns)?;
    for batch in &rows.batches {
        connection.append_arrow(table, batch)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Int64Array, RecordBatch, TimestampMicrosecondArray};
    use mergus_ports::real::RealDatabase;
    use mergus_ports::{Database, DatabaseLocation, sql};

    use super::{Rows, load};

    /// The tests of a table read its rows whole, an instant of any zone included.
    #[test]
    fn mg_req_0604_1_the_rows_of_a_candidate_are_loaded_whole() {
        let ids: ArrayRef = Arc::new(Int64Array::from(vec![Some(1), None]));
        let instants = TimestampMicrosecondArray::from(vec![Some(1_700_000_000_000_000), None]);
        let instants: ArrayRef = Arc::new(instants.with_timezone("America/Lima"));
        let batch = RecordBatch::try_from_iter([("id", ids), ("made", instants)]).unwrap();
        let rows = Rows {
            schema: batch.schema(),
            batches: vec![batch.clone(), batch],
        };
        let database = RealDatabase::new("".as_ref());
        let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
        load(connection.as_mut(), "orders", &rows).unwrap();
        let sql = sql!("SELECT 1 FROM orders WHERE id = 1 AND made = to_timestamp(1700000000)");
        let found = connection.query_arrow(&sql, &[]).unwrap();
        assert_eq!(found.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
        let nulls = sql!("SELECT 1 FROM orders WHERE id IS NULL AND made IS NULL");
        let found = connection.query_arrow(&nulls, &[]).unwrap();
        assert_eq!(found.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
    }
}
