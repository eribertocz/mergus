//! The Arrow side of a load by chunks: the unfinished load to resume (MG-REQ-0418.2), the
//! rows a chunk appends to `__changes` (MG-REQ-0412.3, MG-REQ-0415.2).

use std::collections::{BTreeMap, BTreeSet};

use arrow::array::{AsArray, BooleanArray, RecordBatch};
use arrow::compute::{cast, concat_batches, filter_record_batch};
use arrow::datatypes::{DataType, SchemaRef, TimeUnit, TimestampMicrosecondType};
use arrow::error::ArrowError;
use arrow::row::{OwnedRow, RowConverter, SortField};
use mergus_adapter::{AdapterError, BatchStream, RowFilter, StorageAdapter, VersionRef};
use mergus_ports::Timestamp;

use crate::RawError;
use crate::raw_reads::{of_load, read, rows_at};
use crate::raw_rows::{Keys, METADATA, Metadata, conform, with_metadata};

/// The rows of `table` at `version`, `None` when there is no version or no such table yet.
pub(crate) fn read_or_none(
    adapter: &dyn StorageAdapter,
    table: &str,
    version: Option<&VersionRef>,
) -> Result<Option<RecordBatch>, RawError> {
    let Some(version) = version else {
        return Ok(None);
    };
    let stream = match adapter.read_at(table, version) {
        Ok(stream) => stream,
        Err(AdapterError::VersionUnavailable { .. }) => return Ok(None),
        Err(error) => return Err(RawError::Storage(error)),
    };
    let rows = |error: ArrowError| RawError::Rows {
        table: table.to_owned(),
        error,
    };
    // The stream fails where the storage does, as it reads (MG-REQ-0279).
    let batches = stream
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| RawError::Storage(AdapterError::Arrow(error)))?;
    let Some(first) = batches.first() else {
        return Ok(None);
    };
    Ok(Some(
        concat_batches(&first.schema(), &batches).map_err(rows)?,
    ))
}

/// The `_load_id` of each row of `batch`.
pub(crate) fn load_ids(batch: &RecordBatch) -> Result<Vec<String>, ArrowError> {
    let column = batch
        .column_by_name(METADATA[0])
        .ok_or_else(|| ArrowError::SchemaError("the rows have no `_load_id`".to_owned()))?;
    let column = cast(column, &DataType::Utf8)?;
    Ok(column
        .as_string::<i32>()
        .iter()
        .map(|id| id.unwrap_or_default().to_owned())
        .collect())
}

/// The rows of `history` whose `_load_id` is in `recorded`: what readers see of `__changes`
/// (MG-REQ-0518.1).
pub(crate) fn finished(
    history: &RecordBatch,
    recorded: &BTreeSet<String>,
) -> Result<RecordBatch, ArrowError> {
    let mask: BooleanArray = load_ids(history)?
        .iter()
        .map(|id| Some(recorded.contains(id)))
        .collect();
    filter_record_batch(history, &mask)
}

/// The load of `__changes` to resume (MG-REQ-0418.2).
#[derive(Clone, Debug)]
pub(crate) struct Unfinished {
    /// Its load id.
    pub(crate) load_id: String,
    /// Its `_extracted_at`.
    pub(crate) extracted_at: Timestamp,
    /// A batch whose one row holds its largest key.
    pub(crate) last: RecordBatch,
    /// Whether it has a row that is not a delete.
    pub(crate) live: bool,
}

/// What is known of one unfinished load while the rows of `__changes` are read.
struct Known {
    largest: OwnedRow,
    last: RecordBatch,
    live: bool,
}

/// The latest unfinished load among `rows`, those of `__changes` after the last recorded
/// load, by `_extracted_at` then load id, with its largest key (MG-REQ-0418.2). A load of
/// `recorded` is finished or failed.
pub(crate) fn unfinished(
    rows: BatchStream,
    recorded: &BTreeSet<String>,
    key: &[String],
) -> Result<Option<Unfinished>, RawError> {
    let failed = |error| RawError::Rows {
        table: "__changes".to_owned(),
        error,
    };
    let mut loads: BTreeMap<(i64, String), Known> = BTreeMap::new();
    for batch in rows {
        let batch = read(batch)?;
        let ids = load_ids(&batch).map_err(failed)?;
        if ids.iter().all(|id| recorded.contains(id)) {
            continue;
        }
        let at = extracted_at(&batch).map_err(failed)?;
        let deleted = deleted_flags(&batch).map_err(failed)?;
        let keys = Keys::new(&batch.schema(), key).map_err(failed)?;
        let keys = keys.of(&batch).map_err(failed)?;
        for (row, (id, key)) in ids.into_iter().zip(keys).enumerate() {
            if recorded.contains(&id) {
                continue;
            }
            let known = loads.entry((at[row], id)).or_insert_with(|| Known {
                largest: key.clone(),
                last: batch.slice(row, 1),
                live: false,
            });
            known.live |= !deleted[row];
            if key.cmp(&known.largest).is_gt() {
                known.last = batch.slice(row, 1);
                known.largest = key;
            }
        }
    }
    Ok(loads
        .pop_last()
        .map(|((micros, load_id), known)| Unfinished {
            load_id,
            extracted_at: Timestamp::from_unix_nanos(i128::from(micros) * 1_000),
            last: known.last,
            live: known.live,
        }))
}

/// The `_extracted_at` of each row of `batch`, in microseconds since the epoch.
pub(crate) fn extracted_at(batch: &RecordBatch) -> Result<Vec<i64>, ArrowError> {
    let at = batch
        .column_by_name(METADATA[1])
        .ok_or_else(|| ArrowError::SchemaError("the rows have no `_extracted_at`".to_owned()))?;
    let utc = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let at = cast(at, &utc)?;
    let at = at.as_primitive::<TimestampMicrosecondType>();
    Ok(at.values().to_vec())
}

/// Whether the last commit of the unfinished load `load`, of a table keyed by `key`, was
/// made: `current`, at `version`, holds rows of it or, when the load only deletes, no longer
/// holds the key of one of its deletes (MG-REQ-0418.2). Before that commit none of its rows
/// is current, and the keys it deletes still are.
pub(crate) fn finalized(
    raw: &dyn StorageAdapter,
    current: &str,
    version: Option<&VersionRef>,
    load: &Unfinished,
    key: &[String],
) -> Result<bool, RawError> {
    let failed = |error| RawError::Rows {
        table: current.to_owned(),
        error,
    };
    let rows = if load.live {
        of_load(&load.load_id)
    } else {
        let keys = Keys::new(&load.last.schema(), key).map_err(failed)?;
        RowFilter::Keys(keys.batch([&load.last]).map_err(failed)?)
    };
    let Some(rows) = rows_at(raw, current, version, Some(&rows))? else {
        return Ok(false);
    };
    let mut found = false;
    for batch in rows {
        found |= read(batch)?.num_rows() != 0;
        if found {
            break;
        }
    }
    Ok(found == load.live)
}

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
