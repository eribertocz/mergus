//! The bound of an incremental load (MG-REQ-0465): the largest value its source held in the
//! incremental column when the load began, which is the watermark the load leaves. It is in
//! `raw._load_bounds`, written in the commit of the first rows of its load, so that a load
//! resumed after an interruption still ends with it.

use std::sync::Arc;

use arrow::array::{Array, ArrayRef, AsArray, RecordBatch, RecordBatchIterator, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, StorageAdapter, VersionRef};
use mergus_ports::{PortError, quote_identifier, quote_qualified, sql};
use mergus_source::{AttachedSource, DeclaredTable, ExtractError};

use crate::RawError;
use crate::chunk_load::{TableLoad, rows_error};
use crate::chunk_rows::Unfinished;
use crate::chunk_step::Step;
use crate::raw_reads::{of_table, read, rows_at};

/// The table of the bounds inside the raw catalog: one row for each source and table
/// (MG-REQ-0465.5).
const LOAD_BOUNDS: &str = "_load_bounds";

/// The columns that name the row of a table.
const KEY: [&str; 2] = ["source", "table"];

/// The largest non-NULL value of the incremental column `table` has in `attached`, in the text
/// DuckDB gives for `CAST(value AS VARCHAR)` (MG-REQ-0413); `None` without a value, or for a
/// table without `incremental` (MG-REQ-0465.1).
pub(crate) fn largest(
    attached: &mut AttachedSource,
    table: &DeclaredTable,
) -> Result<Option<String>, ExtractError> {
    let Some(column) = &table.incremental else {
        return Ok(None);
    };
    let sql = sql!(
        "SELECT CAST(max({column}) AS VARCHAR) FROM {from}",
        column = quote_identifier(column),
        from = quote_qualified(&[&attached.alias, &table.name])
    );
    let rows = attached.connection.query_arrow(&sql, &[])?;
    let text = rows
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .and_then(|batch| batch.columns().first())
        .and_then(|column| column.as_string_opt::<i32>())
        .ok_or_else(|| PortError::Failed(format!("DuckDB returned no text for `{column}`")))?;
    Ok(text.is_valid(0).then(|| text.value(0).to_owned()))
}

/// The bound raw holds for `resumed`, the unfinished load of `load`; `None` when it has none: an
/// earlier version of Mergus began it, its source had no value, or the incremental column is
/// another since (MG-REQ-0465.3, MG-REQ-0465.6).
pub(crate) fn recorded(
    raw: &dyn StorageAdapter,
    load: &TableLoad<'_>,
    resumed: Option<&Unfinished>,
) -> Result<Option<String>, RawError> {
    let (Some(incremental), Some(resumed)) = (&load.table.incremental, resumed) else {
        return Ok(None);
    };
    let failed = |error| rows_error(load, error);
    let of_table = of_table(&load.source.name, &load.table.name).map_err(failed)?;
    let version = load.raw_version.as_ref();
    let rows = rows_at(raw, LOAD_BOUNDS, version, Some(&of_table))?;
    for batch in rows.into_iter().flatten() {
        let batch = read(batch)?;
        let ids = text(&batch, "load_id").map_err(failed)?;
        let columns = text(&batch, "column").map_err(failed)?;
        let bounds = text(&batch, "bound").map_err(failed)?;
        let found = (0..batch.num_rows())
            .find(|row| ids.value(*row) == resumed.load_id && columns.value(*row) == incremental);
        if let Some(row) = found {
            return Ok(bounds.is_valid(row).then(|| bounds.value(row).to_owned()));
        }
    }
    Ok(None)
}

/// The text column `name` of `batch`.
fn text<'b>(batch: &'b RecordBatch, name: &str) -> Result<&'b StringArray, ArrowError> {
    batch
        .column_by_name(name)
        .and_then(|column| column.as_string_opt::<i32>())
        .ok_or_else(|| ArrowError::SchemaError(format!("no text column `{name}`")))
}

/// Writes the bound of the load of `step` to `raw`, at `version`, in place of that of the
/// table's load before it: called with the first rows of the load, for the commit that holds
/// them (MG-REQ-0465.1, MG-REQ-0465.5). A resumed load keeps what raw has, and a table without
/// `incremental` has no bound.
pub(crate) fn write(
    raw: &mut dyn StorageAdapter,
    version: Option<&VersionRef>,
    step: &Step<'_>,
) -> Result<(), RawError> {
    let load = step.load;
    let Some(column) = load.table.incremental.as_ref().filter(|_| !step.resumed) else {
        return Ok(());
    };
    let cells = [
        (KEY[0], Some(load.source.name.as_str())),
        (KEY[1], Some(load.table.name.as_str())),
        ("load_id", Some(step.load_id.as_str())),
        ("column", Some(column.as_str())),
        ("bound", step.bound.as_deref()),
    ];
    let fields: Vec<Field> = cells
        .iter()
        .map(|(name, _)| Field::new(*name, DataType::Utf8, *name == "bound"))
        .collect();
    let values = cells
        .iter()
        .map(|(_, cell)| Arc::new(StringArray::from(vec![*cell])) as ArrayRef);
    let row = RecordBatch::try_new(Arc::new(Schema::new(fields)), values.collect());
    let row = row.map_err(|error| rows_error(load, error))?;
    let stream = |row: RecordBatch| {
        let schema = row.schema();
        Box::new(RecordBatchIterator::new([Ok(row)], schema))
    };
    let key = KEY.map(str::to_owned);
    raw.write_rows(LOAD_BOUNDS, version, &key, stream(row.clone()), stream(row))
        .map_err(|error: AdapterError| RawError::Storage(error))
}
