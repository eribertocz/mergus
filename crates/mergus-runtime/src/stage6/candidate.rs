//! The rows of a candidate, read from the work zone, and loaded into a DuckDB connection for
//! its tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, SchemaRef, TimeUnit};
use arrow::ipc::reader::FileReader;
use mergus_adapter::BatchStream;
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
    let path = result(root, fingerprint);
    let failed =
        |reason: String| PortError::Failed(format!("the candidate `{}`: {reason}", path.display()));
    let reader =
        FileReader::try_new(files.open(&path)?, None).map_err(|e| failed(e.to_string()))?;
    let schema = reader.schema();
    let batches = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| failed(e.to_string()))?;
    Ok(Rows { schema, batches })
}

/// Creates the table `table` of the main schema of `connection` with the columns of `rows`,
/// then appends them.
///
/// # Errors
///
/// Fails with [`PortError::UnsupportedType`] for a column a run cannot carry, and with the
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
                data_type,
            })
        })
        .collect::<Result<Vec<_>, PortError>>()?;
    connection.create_empty_table(None, table, &columns)?;
    for batch in &rows.batches {
        connection.append_arrow(table, batch)?;
    }
    Ok(())
}

/// The DuckDB type of an Arrow type a run carries.
fn duckdb_type(data_type: &DataType) -> Option<String> {
    let name = match data_type {
        DataType::Boolean => "BOOLEAN",
        DataType::Int8 => "TINYINT",
        DataType::Int16 => "SMALLINT",
        DataType::Int32 => "INTEGER",
        DataType::Int64 => "BIGINT",
        DataType::UInt8 => "UTINYINT",
        DataType::UInt16 => "USMALLINT",
        DataType::UInt32 => "UINTEGER",
        DataType::UInt64 => "UBIGINT",
        DataType::Float32 => "FLOAT",
        DataType::Float64 => "DOUBLE",
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => "VARCHAR",
        DataType::Binary | DataType::LargeBinary => "BLOB",
        DataType::Date32 => "DATE",
        DataType::Time64(TimeUnit::Microsecond) => "TIME",
        DataType::Timestamp(unit, zone) => return Some(timestamp(*unit, zone.is_some())),
        DataType::Decimal128(precision, scale) => {
            return Some(format!("DECIMAL({precision},{scale})"));
        }
        _ => return None,
    };
    Some(name.to_owned())
}

/// The DuckDB timestamp type of `unit`, with a time zone or not.
fn timestamp(unit: TimeUnit, zoned: bool) -> String {
    let name = match (unit, zoned) {
        (_, true) => "TIMESTAMP WITH TIME ZONE",
        (TimeUnit::Second, false) => "TIMESTAMP_S",
        (TimeUnit::Millisecond, false) => "TIMESTAMP_MS",
        (TimeUnit::Microsecond, false) => "TIMESTAMP",
        (TimeUnit::Nanosecond, false) => "TIMESTAMP_NS",
    };
    name.to_owned()
}
