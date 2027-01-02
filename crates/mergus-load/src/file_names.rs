//! The name in the file of each raw column of a file table, `mergus.raw_columns`
//! (MG-REQ-0455.4): one row per raw column a load gives a name to, written with the load's
//! `mergus.loads` row.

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
use crate::leak::check_marks;
use crate::raw_reads::of_table;

/// The table of the names of raw columns.
pub const RAW_COLUMNS: &str = "mergus.raw_columns";

/// The columns of `mergus.raw_columns`, in order, all `VARCHAR`.
const NAMES: [&str; 5] = ["load_id", "connection", "table", "raw_name", "file_name"];

/// The schema of `mergus.raw_columns`.
fn schema() -> SchemaRef {
    Arc::new(Schema::new(
        NAMES
            .iter()
            .map(|name| Field::new(*name, DataType::Utf8, false))
            .collect::<Vec<_>>(),
    ))
}

/// Stages the rows of `given`, the raw columns the load `load`, `[load_id, source, table]`,
/// gave a name to, in `mergus.raw_columns` through `store`, for the commit of the load's
/// `mergus.loads` row.
pub(crate) fn stage_names(
    (store, witness): (&mut dyn StorageAdapter, Option<&Witness>),
    load: [&str; 3],
    given: &[RawColumn],
) -> Result<(), AdapterError> {
    if given.is_empty() {
        return Ok(());
    }
    let batch = rows(load, given).map_err(|error| AdapterError::Storage(Box::new(error)))?;
    check_marks(witness, RAW_COLUMNS, &batch)?;
    let schema = batch.schema();
    store.write(
        RAW_COLUMNS,
        WriteMode::Append,
        Box::new(RecordBatchIterator::new([Ok(batch)], schema)),
    )
}

/// `given` as rows of `mergus.raw_columns`.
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
/// `mergus.raw_columns` at `version` of the loads `ok`; empty when the table does not exist yet.
pub(crate) fn recorded_names(
    store: &dyn StorageAdapter,
    version: Option<&VersionRef>,
    load: [&str; 2],
    ok: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, RawError> {
    let Some(version) = version else {
        return Ok(BTreeMap::new());
    };
    let of_table = of_table(load[0], load[1]).map_err(unreadable)?;
    let stream = match store.read_rows_at(RAW_COLUMNS, version, &of_table) {
        Ok(stream) => stream,
        Err(AdapterError::VersionUnavailable { .. }) => return Ok(BTreeMap::new()),
        Err(error) => return Err(RawError::Registry(error)),
    };
    let mut names = BTreeMap::new();
    for batch in stream {
        let batch = batch.map_err(unreadable)?;
        let [ids, _, _, raws, files] = NAMES.map(|name| text(&batch, name));
        let (ids, raws, files) = (ids?, raws?, files?);
        for index in 0..batch.num_rows() {
            if ok.contains(ids.value(index)) {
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
            "`mergus.raw_columns` has no column `{name}`"
        )))
    })?;
    let column = cast(column, &DataType::Utf8).map_err(unreadable)?;
    Ok(column.as_string::<i32>().clone())
}

/// A failure to read `mergus.raw_columns`.
fn unreadable(error: ArrowError) -> RawError {
    RawError::Registry(AdapterError::Storage(Box::new(error)))
}
