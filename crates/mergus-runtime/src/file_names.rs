//! The name in the file of each raw column of a file table, `ops.raw_columns`
//! (MG-REQ-0455.4): one row per raw column a load gives a name to, written with the load's
//! `ops.loads` row.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, RecordBatchIterator, StringArray};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, StorageAdapter, VersionRef, WriteMode};
use mergus_source::RawColumn;

use mergus_security::Witness;

use crate::RawError;
use crate::leak::check_ops_rows;

/// The table of the names of raw columns inside the ops catalog: `ops.raw_columns`.
pub const RAW_COLUMNS: &str = "raw_columns";

/// The columns of `ops.raw_columns`, in order, all `VARCHAR`.
const NAMES: [&str; 5] = ["load_id", "source", "table", "raw_name", "file_name"];

/// The schema of `ops.raw_columns`.
fn schema() -> SchemaRef {
    Arc::new(Schema::new(
        NAMES
            .iter()
            .map(|name| Field::new(*name, DataType::Utf8, false))
            .collect::<Vec<_>>(),
    ))
}

/// Stages the rows of `given`, the raw columns the load `load`, `[load_id, source, table]`,
/// gave a name to, in `ops.raw_columns` through `ops`, for the commit of the load's
/// `ops.loads` row.
pub(crate) fn stage_names(
    (ops, witness): (&mut dyn StorageAdapter, Option<&Witness>),
    load: [&str; 3],
    given: &[RawColumn],
) -> Result<(), AdapterError> {
    if given.is_empty() {
        return Ok(());
    }
    let batch = rows(load, given).map_err(|error| AdapterError::Storage(Box::new(error)))?;
    check_ops_rows(witness, RAW_COLUMNS, &batch)?;
    let schema = batch.schema();
    ops.write(
        RAW_COLUMNS,
        WriteMode::Append,
        Box::new(RecordBatchIterator::new([Ok(batch)], schema)),
    )
}

/// `given` as rows of `ops.raw_columns`.
fn rows(load: [&str; 3], given: &[RawColumn]) -> Result<RecordBatch, ArrowError> {
    let count = given.len();
    let same = |value: &str| Arc::new(StringArray::from(vec![value; count])) as ArrayRef;
    let each = |pick: fn(&RawColumn) -> &str| {
        Arc::new(given.iter().map(pick).map(Some).collect::<StringArray>()) as ArrayRef
    };
    RecordBatch::try_new(
        schema(),
        vec![
            same(load[0]),
            same(load[1]),
            same(load[2]),
            each(|column| column.raw.as_str()),
            each(|column| column.name.as_str()),
        ],
    )
}

/// The name each raw column of `load`, `[source, table]`, holds by the rows of
/// `ops.raw_columns` at `version` of the loads `ok`; empty when the table does not exist yet.
pub(crate) fn recorded_names(
    ops: &dyn StorageAdapter,
    version: Option<&VersionRef>,
    load: [&str; 2],
    ok: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, RawError> {
    let Some(version) = version else {
        return Ok(BTreeMap::new());
    };
    let stream = match ops.read_at(RAW_COLUMNS, version) {
        Ok(stream) => stream,
        Err(AdapterError::VersionUnavailable { .. }) => return Ok(BTreeMap::new()),
        Err(error) => return Err(RawError::Registry(error)),
    };
    let mut names = BTreeMap::new();
    for batch in stream {
        let batch = batch.map_err(unreadable)?;
        let [ids, sources, tables, raws, files] = NAMES.map(|name| text(&batch, name));
        let (ids, sources, tables) = (ids?, sources?, tables?);
        let (raws, files) = (raws?, files?);
        for index in 0..batch.num_rows() {
            if sources.value(index) == load[0]
                && tables.value(index) == load[1]
                && ok.contains(ids.value(index))
            {
                names
                    .entry(raws.value(index).to_owned())
                    .or_insert_with(|| files.value(index).to_owned());
            }
        }
    }
    Ok(names)
}

/// The column `name` of `batch` as text.
fn text(batch: &RecordBatch, name: &str) -> Result<StringArray, RawError> {
    let column = batch.column_by_name(name).ok_or_else(|| {
        unreadable(ArrowError::SchemaError(format!(
            "`ops.raw_columns` has no column `{name}`"
        )))
    })?;
    let column = cast(column, &DataType::Utf8).map_err(unreadable)?;
    Ok(column.as_string::<i32>().clone())
}

/// A failure to read `ops.raw_columns`.
fn unreadable(error: ArrowError) -> RawError {
    RawError::Registry(AdapterError::Storage(Box::new(error)))
}
