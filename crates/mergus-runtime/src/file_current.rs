//! The current table of a file table, defined by file (MG-REQ-0457).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{Array, AsArray, BooleanArray, RecordBatch, UInt32Array};
use arrow::compute::{cast, filter_record_batch, take_record_batch};
use arrow::datatypes::{DataType, SchemaRef};
use arrow::error::ArrowError;

use crate::file_rows::{FILE_COLUMNS, widened};
use crate::raw_rows::{Keys, METADATA, Metadata, with_metadata};

/// What the last commit of a file load writes.
#[derive(Debug)]
pub(crate) struct Final {
    /// The current table.
    pub(crate) current: RecordBatch,
    /// The delete rows to append to `__changes` (MG-REQ-0518.2).
    pub(crate) deletes: RecordBatch,
}

/// The files whose earlier rows leave the current table.
#[derive(Debug, Default)]
pub(crate) struct Leaving {
    /// Changed files: with `key`, their keys that no row of the load gives are deleted
    /// (MG-REQ-0457.3).
    pub(crate) changed: BTreeSet<String>,
    /// Vanished files under `vanished = "delete"`: their rows are deleted (MG-REQ-0457.4).
    pub(crate) vanished: BTreeSet<String>,
}

/// A key that one file gives twice (MG-REQ-0518.3).
#[derive(Debug)]
pub(crate) struct Repeated {
    /// The key, as `column = value` pairs.
    pub(crate) key: String,
}

/// The current table after a load: the rows of `prior` whose file does not leave, then the
/// load's rows `loaded`, in the order files were read; with `key`, the row of the file read
/// last wins (MG-REQ-0457.1, MG-REQ-0457.2). The rows that leave and are deleted become
/// delete rows with `metadata`.
pub(crate) fn final_rows(
    prior: Option<&RecordBatch>,
    loaded: &RecordBatch,
    leaving: &Leaving,
    key: &[String],
    metadata: &Metadata,
) -> Result<Result<Final, Repeated>, ArrowError> {
    let schema = loaded.schema();
    let prior = match prior {
        Some(prior) => widened(std::slice::from_ref(prior), &schema)?,
        None => RecordBatch::new_empty(Arc::clone(&schema)),
    };
    let files = texts(&prior, FILE_COLUMNS[0])?;
    let stays = |file: &Option<String>| {
        file.as_ref()
            .is_none_or(|file| !leaving.changed.contains(file) && !leaving.vanished.contains(file))
    };
    let kept_mask: BooleanArray = files.iter().map(|file| Some(stays(file))).collect();
    let kept = filter_record_batch(&prior, &kept_mask)?;
    let gone_mask: BooleanArray = files.iter().map(|file| Some(!stays(file))).collect();
    let gone = filter_record_batch(&prior, &gone_mask)?;
    let all = widened(&[kept, loaded.clone()], &schema)?;
    let (current, deleted) = if key.is_empty() {
        let vanished: BooleanArray = texts(&gone, FILE_COLUMNS[0])?
            .iter()
            .map(|file| Some(file.as_ref().is_some_and(|f| leaving.vanished.contains(f))))
            .collect();
        (all, filter_record_batch(&gone, &vanished)?)
    } else {
        let keys = Keys::new(&schema, key)?;
        if let Some(repeated) = repeated(&keys, loaded)? {
            return Ok(Err(repeated));
        }
        let current = latest(&keys, &all)?;
        let present = keys.set(std::slice::from_ref(&current))?;
        let lost: BooleanArray = keys
            .of(&gone)?
            .into_iter()
            .map(|row| Some(!present.contains(&row)))
            .collect();
        (current, filter_record_batch(&gone, &lost)?)
    };
    let deletes = as_deletes(&deleted, &schema, metadata)?;
    Ok(Ok(Final { current, deletes }))
}

/// `rows` as delete rows of the load of `metadata` (MG-REQ-0518.2).
fn as_deletes(
    rows: &RecordBatch,
    schema: &SchemaRef,
    metadata: &Metadata,
) -> Result<RecordBatch, ArrowError> {
    let count = schema.fields().len() - METADATA.len();
    with_metadata(rows, count, schema, metadata, true)
}

/// The rows of `rows` that are the last of their key.
fn latest(keys: &Keys, rows: &RecordBatch) -> Result<RecordBatch, ArrowError> {
    let mut last = BTreeMap::new();
    for (index, key) in keys.of(rows)?.into_iter().enumerate() {
        last.insert(key, index);
    }
    let mut indices: Vec<u32> = last
        .into_values()
        .filter_map(|index| u32::try_from(index).ok())
        .collect();
    indices.sort_unstable();
    take_record_batch(rows, &UInt32Array::from(indices))
}

/// The first key that one file of `loaded` gives twice.
fn repeated(keys: &Keys, loaded: &RecordBatch) -> Result<Option<Repeated>, ArrowError> {
    let files = texts(loaded, FILE_COLUMNS[0])?;
    let mut seen = BTreeSet::new();
    for (index, key) in keys.of(loaded)?.into_iter().enumerate() {
        let file = files.get(index).cloned().flatten();
        if !seen.insert((file, key)) {
            return Ok(Some(Repeated {
                key: keys.show(loaded, index)?,
            }));
        }
    }
    Ok(None)
}

/// The text values of column `name` of `batch`.
pub(crate) fn texts(batch: &RecordBatch, name: &str) -> Result<Vec<Option<String>>, ArrowError> {
    let column = batch
        .column_by_name(name)
        .ok_or_else(|| ArrowError::SchemaError(format!("the rows have no `{name}`")))?;
    let column = cast(column, &DataType::Utf8)?;
    let column = column.as_string::<i32>();
    Ok((0..column.len())
        .map(|index| (!column.is_null(index)).then(|| column.value(index).to_owned()))
        .collect())
}
