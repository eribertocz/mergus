//! The Arrow side of a load by chunks: the rows a chunk adds to `__changes` (MG-REQ-0412.3,
//! MG-REQ-0415.2).

use std::collections::{BTreeMap, BTreeSet};

use arrow::array::{AsArray, BooleanArray, RecordBatch};
use arrow::compute::{concat_batches, filter_record_batch};
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::row::{OwnedRow, RowConverter, SortField};

use crate::raw_rows::{Keys, METADATA, Metadata, conform, with_metadata};

/// The current rows of the keys of one chunk, by key, with the comparable form of their
/// source columns.
pub(crate) struct Current {
    pub(crate) keys: Keys,
    converter: RowConverter,
    count: usize,
    by_key: BTreeMap<OwnedRow, OwnedRow>,
}

impl Current {
    /// The current rows `rows`, of the raw `schema` whose first `count` columns are the
    /// source's, keyed by `key`.
    pub(crate) fn new(
        rows: &RecordBatch,
        schema: &SchemaRef,
        count: usize,
        key: &[String],
    ) -> Result<Self, ArrowError> {
        let keys = Keys::new(schema, key)?;
        let sort = schema.fields().iter().take(count);
        let converter = RowConverter::new(
            sort.map(|field| SortField::new(field.data_type().clone()))
                .collect(),
        )?;
        let values = converter.convert_columns(&rows.columns()[..count])?;
        let mut by_key = BTreeMap::new();
        for (row, key) in keys.of(rows)?.into_iter().enumerate() {
            by_key.insert(key, values.row(row).owned());
        }
        Ok(Self {
            keys,
            converter,
            count,
            by_key,
        })
    }

    /// The rows of `chunk`, of the raw schema, that are not the current row of their key:
    /// a re-read row whose source columns are unchanged is not a new version (MG-REQ-0412.3).
    pub(crate) fn changed(&self, chunk: &RecordBatch) -> Result<RecordBatch, ArrowError> {
        let values = self
            .converter
            .convert_columns(&chunk.columns()[..self.count])?;
        let mask: BooleanArray = self
            .keys
            .of(chunk)?
            .iter()
            .enumerate()
            .map(|(row, key)| {
                Some(
                    self.by_key
                        .get(key)
                        .is_none_or(|known| known.row() != values.row(row)),
                )
            })
            .collect();
        filter_record_batch(chunk, &mask)
    }

    /// The rows of `chunk` whose key is current: a delete of a row that never was current, or
    /// was already deleted, is not a change.
    pub(crate) fn present(&self, chunk: &RecordBatch) -> Result<RecordBatch, ArrowError> {
        let mask: BooleanArray = self
            .keys
            .of(chunk)?
            .iter()
            .map(|key| Some(self.by_key.contains_key(key)))
            .collect();
        filter_record_batch(chunk, &mask)
    }

    /// The first key of `batches` already in `seen`, or read twice in them, shown as
    /// `column = value` pairs; each new key is added to `seen` (MG-REQ-0518.3).
    pub(crate) fn repeated(
        &self,
        seen: &mut BTreeSet<OwnedRow>,
        batches: &[RecordBatch],
    ) -> Result<Option<String>, ArrowError> {
        for batch in batches {
            for (row, key) in self.keys.of(batch)?.into_iter().enumerate() {
                if !seen.insert(key) {
                    return Ok(Some(self.keys.show(batch, row)?));
                }
            }
        }
        Ok(None)
    }
}

/// The `_deleted` of each row of `batch`.
pub(crate) fn deleted_flags(batch: &RecordBatch) -> Result<Vec<bool>, ArrowError> {
    let column = batch
        .column_by_name(METADATA[2])
        .ok_or_else(|| ArrowError::SchemaError("the rows have no `_deleted`".to_owned()))?;
    Ok(column
        .as_boolean()
        .iter()
        .map(|deleted| deleted == Some(true))
        .collect())
}

/// `batches` of the source's rows, with the metadata of `metadata`, in one batch of the raw
/// `schema`; `deleted` marks them deletes (MG-REQ-0518.2).
pub(crate) fn stamped(
    batches: &[RecordBatch],
    source: &SchemaRef,
    schema: &SchemaRef,
    metadata: &Metadata,
    deleted: bool,
) -> Result<RecordBatch, ArrowError> {
    let count = source.fields().len();
    let mut stamped = Vec::new();
    for batch in batches {
        let batch = conform(batch, source)?;
        stamped.push(with_metadata(&batch, count, schema, metadata, deleted)?);
    }
    concat_batches(schema, &stamped)
}

/// The number of rows of `batch` that hold a value, for counts.
pub(crate) fn count(batch: &RecordBatch) -> i64 {
    i64::try_from(batch.num_rows()).unwrap_or(i64::MAX)
}
