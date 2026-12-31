//! The complete raws of a store (MG-REQ-0757.3): each version of it that held every table that
//! was to load and that a model reads, with the tables whose rows were then of an earlier load.

use std::collections::BTreeSet;
use std::sync::Arc;

use arrow::array::{
    AsArray, Int64Array, RecordBatch, RecordBatchIterator, StringArray, TimestampMicrosecondArray,
};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, StorageAdapter, VersionRef, WriteMode};
use mergus_ports::Timestamp;
use serde_json::{Value, json};

use crate::RawError;
use crate::raw_reads::rows_at;
use crate::registry::{micros, utc};
use crate::registry_read::{times, unreadable};

/// The table of the complete raws.
const COMPLETE: &str = "mergus.complete_raw";

/// A table of raw whose rows are of an earlier load than the others (MG-REQ-0755.3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OlderInput {
    /// Its lowercase name, `raw.<table>`.
    pub table: String,
    /// When its rows were loaded, in microseconds since the epoch.
    pub loaded_at: Timestamp,
}

/// One complete raw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteRaw {
    /// The version of the store that holds it.
    pub version: VersionRef,
    /// When it was complete: the date of the data that reports show (MG-REQ-0754.3).
    pub at: Timestamp,
    /// The tables that it lacks and a person goes on without, sorted by name.
    pub older: Vec<OlderInput>,
}

impl CompleteRaw {
    /// The tables of [`CompleteRaw::older`], by name.
    #[must_use]
    pub fn older_tables(&self) -> BTreeSet<&str> {
        self.older
            .iter()
            .map(|input| input.table.as_str())
            .collect()
    }
}

/// Writes `complete` through `store`, for the next commit.
pub(crate) fn record(
    store: &mut dyn StorageAdapter,
    complete: &CompleteRaw,
) -> Result<(), AdapterError> {
    let batch = row(complete).map_err(|error| AdapterError::Storage(Box::new(error)))?;
    let schema = batch.schema();
    let rows = RecordBatchIterator::new([Ok(batch)], schema);
    store.write(COMPLETE, WriteMode::Append, Box::new(rows))
}

/// `complete` as a row of the table.
fn row(complete: &CompleteRaw) -> Result<RecordBatch, ArrowError> {
    let older = complete
        .older
        .iter()
        .map(|input| json!({"table": input.table, "loaded_at": micros(input.loaded_at)}));
    let older = Value::Array(older.collect()).to_string();
    let version = complete.version.as_str().parse::<i64>();
    let version = version.map_err(|error| ArrowError::CastError(error.to_string()))?;
    let at = TimestampMicrosecondArray::from(vec![micros(complete.at)]).with_timezone("UTC");
    let schema = Schema::new(vec![
        Field::new("version", DataType::Int64, false),
        Field::new("completed_at", utc(), false),
        Field::new("older_inputs", DataType::Utf8, false),
    ]);
    RecordBatch::try_new(
        Arc::new(schema),
        vec![
            Arc::new(Int64Array::from(vec![version])),
            Arc::new(at),
            Arc::new(StringArray::from(vec![older])),
        ],
    )
}

/// The last complete raw recorded in `store` at `version`; `None` before the first one.
///
/// # Errors
///
/// Returns [`RawError::Registry`] or [`RawError::Storage`] when it cannot be read.
pub fn last_complete(
    store: &dyn StorageAdapter,
    version: &VersionRef,
) -> Result<Option<CompleteRaw>, RawError> {
    let mut last: Option<CompleteRaw> = None;
    for batch in rows_at(store, COMPLETE, Some(version), None)?
        .into_iter()
        .flatten()
    {
        for found in complete(&batch.map_err(unreadable)?)? {
            let number = |complete: &CompleteRaw| complete.version.as_str().parse::<i64>().ok();
            if last
                .as_ref()
                .is_none_or(|last| number(last) <= number(&found))
            {
                last = Some(found);
            }
        }
    }
    Ok(last)
}

/// The complete raws of the rows of `batch`.
fn complete(batch: &RecordBatch) -> Result<Vec<CompleteRaw>, RawError> {
    let missing = |name: &str| unreadable(ArrowError::SchemaError(format!("no column `{name}`")));
    let versions = batch
        .column_by_name("version")
        .and_then(|column| column.as_primitive_opt::<Int64Type>())
        .ok_or_else(|| missing("version"))?;
    let older = batch
        .column_by_name("older_inputs")
        .and_then(|column| column.as_string_opt::<i32>())
        .ok_or_else(|| missing("older_inputs"))?;
    let at = times(batch, "completed_at")?;
    let rows = at.into_iter().enumerate();
    Ok(rows
        .filter_map(|(row, at)| {
            Some(CompleteRaw {
                version: VersionRef::new(versions.value(row).to_string()),
                at: at?,
                older: older_of(older.value(row)),
            })
        })
        .collect())
}

/// The tables of the JSON `text`.
fn older_of(text: &str) -> Vec<OlderInput> {
    let listed: Vec<Value> = serde_json::from_str(text).unwrap_or_default();
    let inputs = listed.iter().filter_map(|input| {
        let micros = input.get("loaded_at")?.as_i64()?;
        Some(OlderInput {
            table: input.get("table")?.as_str()?.to_owned(),
            loaded_at: Timestamp::from_unix_nanos(i128::from(micros) * 1_000),
        })
    });
    inputs.collect()
}
