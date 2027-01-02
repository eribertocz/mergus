//! The rows of a candidate, read from the work zone, and loaded into a DuckDB connection for
//! its tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use mergus_adapter::BatchStream;
use mergus_ports::types::duckdb_type;
use mergus_ports::{DatabaseConnection, FileSystem, PortError, ResultColumn, SeekRead, message};

use super::{CANDIDATE, failure};
use crate::{CANDIDATES, Candidate, RESULT};

/// The rows of one candidate, read from its file only while they are used: a run has as many as
/// models, and each can be larger than the memory (MG-REQ-0906.6).
pub(super) struct Rows {
    /// Their schema.
    pub(super) schema: SchemaRef,
    /// How many they are.
    pub(super) count: i64,
    /// Their file.
    path: PathBuf,
}

impl Rows {
    /// The rows as a stream for the gold adapter, from their file in `files`.
    pub(super) fn stream<'a>(&self, files: &'a dyn FileSystem) -> Candidate<'a> {
        let path = self.path.clone();
        Candidate::new(Arc::clone(&self.schema), move || {
            open(files, &path)
                .map(|rows| Box::new(rows) as BatchStream)
                .map_err(|error| failure("candidates", CANDIDATE, error.text()))
        })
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

/// The rows of a result file.
type Reader = FileReader<Box<dyn SeekRead>>;

/// Opens the result file `path`.
fn open(files: &dyn FileSystem, path: &Path) -> Result<Reader, PortError> {
    FileReader::try_new(files.open(path)?, None).map_err(|error| unread(path, &error))
}

/// The failure `error` to read the result file `path`.
fn unread(path: &Path, error: &ArrowError) -> PortError {
    PortError::Failed(message!(
        "publish-candidate",
        path = path.display(),
        reason = error.to_string()
    ))
}

/// The result file of the candidate of `fingerprint`, in the work folder `work`.
fn result(work: &Path, fingerprint: &str) -> PathBuf {
    work.join(CANDIDATES).join(fingerprint).join(RESULT)
}

/// The rows of the candidate of `fingerprint`; `None` when the work folder `work` has none.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the file cannot be read or is not Arrow IPC.
pub(super) fn read(
    files: &dyn FileSystem,
    work: &Path,
    fingerprint: &str,
) -> Result<Option<Rows>, PortError> {
    let path = result(work, fingerprint);
    if !files.exists(&path)? {
        return Ok(None);
    }
    read_file(files, &path).map(Some)
}

/// The rows of the result file `path`.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the file cannot be read or is not Arrow IPC.
pub(super) fn read_file(files: &dyn FileSystem, path: &Path) -> Result<Rows, PortError> {
    // The batches of no column still say how many rows they have.
    let counted = FileReader::try_new(files.open(path)?, Some(Vec::new()));
    let counted = counted.map_err(|error| unread(path, &error))?;
    let mut count = 0_usize;
    for batch in counted {
        count += batch.map_err(|error| unread(path, &error))?.num_rows();
    }
    Ok(Rows {
        schema: open(files, path)?.schema(),
        count: i64::try_from(count).unwrap_or(i64::MAX),
        path: path.to_owned(),
    })
}

/// The column names of the candidate of `fingerprint`, read from its schema alone; `None` when the
/// work folder `work` has none.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when the file cannot be read or is not Arrow IPC.
pub(super) fn columns(
    files: &dyn FileSystem,
    work: &Path,
    fingerprint: &str,
) -> Result<Option<Vec<String>>, PortError> {
    let path = result(work, fingerprint);
    if !files.exists(&path)? {
        return Ok(None);
    }
    let schema = open(files, &path)?.schema();
    let names = schema.fields().iter().map(|field| field.name().clone());
    Ok(Some(names.collect()))
}

/// Creates the table `table` of the main schema of `connection` with the columns of `rows`,
/// in the types the gold adapter stores them as, then appends them from their file in `files`.
///
/// # Errors
///
/// Fails with [`PortError::UnsupportedType`] for a column gold does not store exactly, and with the
/// connection's error otherwise.
pub(super) fn load(
    connection: &mut dyn DatabaseConnection,
    table: &str,
    (files, rows): (&dyn FileSystem, &Rows),
) -> Result<(), PortError> {
    let columns = rows
        .schema
        .fields()
        .iter()
        .map(|field| {
            let data_type = duckdb_type(field)
                .ok_or_else(|| PortError::UnsupportedType(field.data_type().to_string()))?;
            Ok(ResultColumn {
                name: field.name().clone(),
                data_type: data_type.into(),
            })
        })
        .collect::<Result<Vec<_>, PortError>>()?;
    connection.create_empty_table(None, table, &columns)?;
    for batch in open(files, &rows.path)? {
        let batch = batch.map_err(|error| unread(&rows.path, &error))?;
        connection.append_arrow(table, &batch)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Int64Array, RecordBatch, TimestampMicrosecondArray};
    use arrow::ipc::writer::FileWriter;
    use mergus_ports::real::RealDatabase;
    use mergus_ports::{Database, DatabaseLocation, FileSystem, sql};
    use mergus_sim::SimFileSystem;

    use super::{load, read_file};

    /// The tests of a table read its rows whole, an instant of any zone included.
    #[test]
    fn mg_req_0604_1_the_rows_of_a_candidate_are_loaded_whole() {
        let ids: ArrayRef = Arc::new(Int64Array::from(vec![Some(1), None]));
        let instants = TimestampMicrosecondArray::from(vec![Some(1_700_000_000_000_000), None]);
        let instants: ArrayRef = Arc::new(instants.with_timezone("America/Lima"));
        let batch = RecordBatch::try_from_iter([("id", ids), ("made", instants)]).unwrap();
        let files = SimFileSystem::new();
        let path = Path::new("/result.arrow");
        let mut file = FileWriter::try_new(Vec::new(), &batch.schema()).unwrap();
        file.write(&batch).unwrap();
        file.write(&batch).unwrap();
        files.write(path, &file.into_inner().unwrap()).unwrap();
        let rows = read_file(&files, path).unwrap();
        assert_eq!(rows.count, 4);
        let database = RealDatabase::new("".as_ref());
        let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
        load(connection.as_mut(), "orders", (&files, &rows)).unwrap();
        let sql = sql!("SELECT 1 FROM orders WHERE id = 1 AND made = to_timestamp(1700000000)");
        let found = connection.query_arrow(&sql, &[]).unwrap();
        assert_eq!(found.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
        let nulls = sql!("SELECT 1 FROM orders WHERE id IS NULL AND made IS NULL");
        let found = connection.query_arrow(&nulls, &[]).unwrap();
        assert_eq!(found.iter().map(RecordBatch::num_rows).sum::<usize>(), 2);
    }
}
