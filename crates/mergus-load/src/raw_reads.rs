//! What a load reads back from raw: the marks of a table, or the rows of given keys, selected by the storage, never by reading a whole table
//! (MG-REQ-0460, MG-REQ-0285.2).

use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, RecordBatchReader, StringArray};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, BatchStream, RowFilter, StorageAdapter, VersionRef};

use crate::RawError;

/// The marks of the table `table` of `source`.
pub(crate) fn of_table(source: &str, table: &str) -> Result<RowFilter, ArrowError> {
    let one = |value: &str| Arc::new(StringArray::from(vec![value])) as ArrayRef;
    let key = RecordBatch::try_from_iter([("connection", one(source)), ("table", one(table))])?;
    Ok(RowFilter::Keys(key))
}

/// The rows of `table` at `version` that `rows` selects, or every row, as they are read;
/// `None` when there is no version or no such table yet.
pub(crate) fn rows_at(
    adapter: &dyn StorageAdapter,
    table: &str,
    version: Option<&VersionRef>,
    rows: Option<&RowFilter>,
) -> Result<Option<BatchStream>, RawError> {
    let Some(version) = version else {
        return Ok(None);
    };
    let stream = match rows {
        Some(rows) => adapter.read_rows_at(table, version, rows),
        None => adapter.read_at(table, version),
    };
    match stream {
        Ok(stream) => Ok(Some(stream)),
        Err(AdapterError::VersionUnavailable { .. }) => Ok(None),
        Err(error) => Err(RawError::Storage(error)),
    }
}

/// The columns of `table` at `version`, as a batch of no row; `None` when there is no
/// version or no such table yet. The read stops at its first batch.
pub(crate) fn columns_at(
    adapter: &dyn StorageAdapter,
    table: &str,
    version: Option<&VersionRef>,
) -> Result<Option<RecordBatch>, RawError> {
    let stream = rows_at(adapter, table, version, None)?;
    Ok(stream.map(|stream| RecordBatch::new_empty(stream.schema())))
}

/// A batch of a stream of `raw`, whose failure is the storage's (MG-REQ-0279).
pub(crate) fn read(batch: Result<RecordBatch, ArrowError>) -> Result<RecordBatch, RawError> {
    batch.map_err(|error| RawError::Storage(AdapterError::Arrow(error)))
}
