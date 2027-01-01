//! The current table of a file table, defined by file (MG-REQ-0457).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, AsArray, BooleanArray, RecordBatch, StringArray, UInt32Array};
use arrow::compute::{cast, filter_record_batch, take_record_batch};
use arrow::datatypes::{DataType, SchemaRef};
use arrow::error::ArrowError;

use crate::file_rows::FILE_COLUMNS;
use crate::raw_rows::{Keys, METADATA, Metadata, with_metadata};

/// What the last commit of a file load writes.
#[derive(Debug)]
pub(crate) struct Final {
    /// The columns that name the rows of the current table to replace: the key of the table,
    /// or `_source_file` for a table without one.
    pub(crate) key: Vec<String>,
    /// The values of `key` whose rows leave the current table.
    pub(crate) replaced: RecordBatch,
    /// The rows that enter the current table.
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

impl Leaving {
    /// Whether no file leaves.
    pub(crate) fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.vanished.is_empty()
    }

    /// The files as values of `_source_file`, `None` when no file leaves.
    pub(crate) fn files(&self) -> Result<Option<RecordBatch>, ArrowError> {
        let files: StringArray = self
            .changed
            .iter()
            .chain(&self.vanished)
            .map(Some)
            .collect();
        if files.is_empty() {
            return Ok(None);
        }
        RecordBatch::try_from_iter([(FILE_COLUMNS[0], Arc::new(files) as ArrayRef)]).map(Some)
    }
}

/// A key that one file gives twice (MG-REQ-0518.3).
#[derive(Debug)]
pub(crate) struct Repeated {
    /// The key, as `column = value` pairs.
    pub(crate) key: String,
}

/// What a load changes in the current table: the rows of `gone`, those of the files that
/// leave, go, and the load's rows `loaded`, in the order files were read, enter; with `key`,
/// they take the place of the rows of their keys, and the row of the file read last wins
/// (MG-REQ-0457.1, MG-REQ-0457.2). The rows that leave and are deleted become delete rows with
/// `metadata`.
pub(crate) fn final_rows(
    gone: &RecordBatch,
    loaded: &RecordBatch,
    leaving: &Leaving,
    key: &[String],
    metadata: &Metadata,
) -> Result<Result<Final, Repeated>, ArrowError> {
    let schema = loaded.schema();
    // Files without rows may give no column at all, so that no row has a key.
    let given = |column: &String| schema.index_of(column).is_ok();
    let key = match loaded.num_rows() {
        0 if !key.iter().all(given) => &[],
        _ => key,
    };
    let by_file = [FILE_COLUMNS[0].to_owned()];
    let named = if key.is_empty() { &by_file } else { key };
    let keys = Keys::new(&schema, named)?;
    let (current, deleted) = if key.is_empty() {
        let vanished: BooleanArray = texts(gone, FILE_COLUMNS[0])?
            .iter()
            .map(|file| Some(file.as_ref().is_some_and(|f| leaving.vanished.contains(f))))
            .collect();
        (loaded.clone(), filter_record_batch(gone, &vanished)?)
    } else {
        if let Some(repeated) = repeated(&keys, loaded)? {
            return Ok(Err(repeated));
        }
        let given = keys.set(std::slice::from_ref(loaded))?;
        let lost: BooleanArray = keys
            .of(gone)?
            .into_iter()
            .map(|row| Some(!given.contains(&row)))
            .collect();
        (latest(&keys, loaded)?, filter_record_batch(gone, &lost)?)
    };
    Ok(Ok(Final {
        key: named.to_vec(),
        replaced: latest(&keys, &keys.batch([gone, loaded])?)?,
        current,
        deletes: as_deletes(&deleted, &schema, metadata)?,
    }))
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
