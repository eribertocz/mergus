//! The file registry, `mergus.load_files` (MG-REQ-0458): one row per file a load considers,
//! except unchanged ones, written with the load's `mergus.loads` row.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator, StringArray,
    TimestampMicrosecondArray,
};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Int64Type, Schema, SchemaRef, TimestampMicrosecondType};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, BatchStream, StorageAdapter, VersionRef, WriteMode};

use mergus_security::Witness;

use crate::RawError;
use crate::leak::check_marks;
use crate::raw_reads::of_table;
use crate::registry::utc;

/// The table of the file registry.
pub const LOAD_FILES: &str = "mergus.load_files";

/// What a load did with a file: the `status` of `mergus.load_files`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileStatus {
    /// New or changed content, read.
    Read,
    /// Only touched: the content is already loaded (MG-REQ-0453.2).
    Touched,
    /// The content of another file whose rows are current (MG-REQ-0453.3).
    Duplicate,
    /// No longer matches the table's globs.
    Vanished,
}

impl FileStatus {
    /// The value of the status in `mergus.load_files`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Touched => "touched",
            Self::Duplicate => "duplicate",
            Self::Vanished => "vanished",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Self::Read, Self::Touched, Self::Duplicate, Self::Vanished]
            .into_iter()
            .find(|status| status.name() == name)
    }
}

/// One row of `mergus.load_files`, without the load's `load_id`, `connection` and `table`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRecord {
    /// The path relative to `location`.
    pub path: String,
    /// The size in bytes, as listed.
    pub size_bytes: i64,
    /// The modification time as listed, whole seconds since the epoch, UTC.
    pub modified_at: i64,
    /// The SHA-256 of the bytes, lowercase hex; `None` for a vanished file.
    pub sha256: Option<String>,
    /// The rows read; 0 when not read.
    pub rows: i64,
    /// What the load did with it.
    pub status: FileStatus,
    /// The path it duplicates.
    pub duplicate_of: Option<String>,
    /// The CSV dialect used, as JSON.
    pub dialect: Option<String>,
}

/// What the registry knows of one path: its latest row of an `ok` load, and the last hash
/// recorded for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PathState {
    /// The latest row.
    pub(crate) latest: FileRecord,
    /// The last non-NULL `sha256`.
    pub(crate) hash: Option<String>,
}

/// The schema of `mergus.load_files`, in the order of MG-REQ-0458.
fn schema() -> SchemaRef {
    let text = |name: &str, nullable: bool| Field::new(name, DataType::Utf8, nullable);
    Arc::new(Schema::new(vec![
        text("load_id", false),
        text("connection", false),
        text("table", false),
        text("path", false),
        Field::new("size_bytes", DataType::Int64, false),
        Field::new("rows", DataType::Int64, false),
        Field::new("modified_at", utc(), false),
        text("sha256", true),
        text("status", false),
        text("duplicate_of", true),
        text("dialect", true),
    ]))
}

/// Stages the rows of `records` of the load `load_id` of `table` of `source` in
/// `mergus.load_files` through `store`, for the commit of the load's `mergus.loads` row.
pub(crate) fn stage_files(
    (store, witness): (&mut dyn StorageAdapter, Option<&Witness>),
    load: [&str; 3],
    records: &[FileRecord],
) -> Result<(), AdapterError> {
    if records.is_empty() {
        return Ok(());
    }
    let batch = rows(load, records).map_err(|error| AdapterError::Storage(Box::new(error)))?;
    check_marks(witness, LOAD_FILES, &batch)?;
    let schema = batch.schema();
    store.write(
        LOAD_FILES,
        WriteMode::Append,
        Box::new(RecordBatchIterator::new([Ok(batch)], schema)),
    )
}

/// `records` as rows of `mergus.load_files`.
fn rows(load: [&str; 3], records: &[FileRecord]) -> Result<RecordBatch, ArrowError> {
    let count = records.len();
    let same = |value: &str| Arc::new(StringArray::from(vec![value; count])) as ArrayRef;
    let text = |pick: &dyn Fn(&FileRecord) -> Option<String>| {
        Arc::new(records.iter().map(pick).collect::<StringArray>()) as ArrayRef
    };
    let number = |pick: &dyn Fn(&FileRecord) -> i64| {
        Arc::new(records.iter().map(pick).collect::<Int64Array>()) as ArrayRef
    };
    let modified: TimestampMicrosecondArray = records
        .iter()
        .map(|record| Some(record.modified_at.saturating_mul(1_000_000)))
        .collect();
    RecordBatch::try_new(
        schema(),
        vec![
            same(load[0]),
            same(load[1]),
            same(load[2]),
            text(&|record| Some(record.path.clone())),
            number(&|record| record.size_bytes),
            number(&|record| record.rows),
            Arc::new(modified.with_timezone("UTC")),
            text(&|record| record.sha256.clone()),
            text(&|record| Some(record.status.name().to_owned())),
            text(&|record| record.duplicate_of.clone()),
            text(&|record| record.dialect.clone()),
        ],
    )
}

/// The state of each path of `table` of `source` in `mergus.load_files` at `version`, from the
/// rows of the loads of `order`, the loads recorded `ok` in their order; empty when the
/// table does not exist yet.
pub(crate) fn recorded_files(
    store: &dyn StorageAdapter,
    version: Option<&VersionRef>,
    load: [&str; 2],
    order: &[(i64, String)],
) -> Result<BTreeMap<String, PathState>, RawError> {
    let Some(version) = version else {
        return Ok(BTreeMap::new());
    };
    let of_table = of_table(load[0], load[1]).map_err(unreadable)?;
    let stream = match store.read_rows_at(LOAD_FILES, version, &of_table) {
        Ok(stream) => stream,
        Err(AdapterError::VersionUnavailable { .. }) => return Ok(BTreeMap::new()),
        Err(error) => return Err(RawError::Registry(error)),
    };
    file_states(stream, order)
}

/// The state of each path of the one table whose rows of `mergus.load_files` are `stream`, from
/// those of the loads of `order`.
pub(crate) fn file_states(
    stream: BatchStream,
    order: &[(i64, String)],
) -> Result<BTreeMap<String, PathState>, RawError> {
    let rank: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(index, (_, id))| (id.as_str(), index))
        .collect();
    let mut rows: Vec<(usize, FileRecord)> = Vec::new();
    for batch in stream {
        let batch = batch.map_err(unreadable)?;
        for (load_id, record) in parse(&batch)? {
            if let Some(at) = rank.get(load_id.as_str()) {
                rows.push((*at, record));
            }
        }
    }
    rows.sort_by_key(|(at, _)| *at);
    let mut states: BTreeMap<String, PathState> = BTreeMap::new();
    for (_, record) in rows {
        let hash = record.sha256.clone().or_else(|| {
            states
                .get(&record.path)
                .and_then(|state| state.hash.clone())
        });
        states.insert(
            record.path.clone(),
            PathState {
                latest: record,
                hash,
            },
        );
    }
    Ok(states)
}

/// The rows of `batch`, with their load ids.
fn parse(batch: &RecordBatch) -> Result<Vec<(String, FileRecord)>, RawError> {
    let names = ["load_id", "path", "sha256", "status", "duplicate_of"];
    let [ids, paths, hashes, statuses, duplicates] = names.map(|name| text(batch, name));
    let (ids, paths) = (ids?, paths?);
    let (hashes, statuses, duplicates, dialects) =
        (hashes?, statuses?, duplicates?, text(batch, "dialect")?);
    let (sizes, counts) = (number(batch, "size_bytes")?, number(batch, "rows")?);
    let modified = batch
        .column_by_name("modified_at")
        .ok_or_else(|| missing("modified_at"))?;
    let modified = cast(modified, &utc()).map_err(unreadable)?;
    let modified = modified.as_primitive::<TimestampMicrosecondType>();
    let optional = |column: &StringArray, index: usize| {
        (!column.is_null(index)).then(|| column.value(index).to_owned())
    };
    let mut records = Vec::new();
    for index in 0..batch.num_rows() {
        let status = FileStatus::parse(statuses.value(index)).ok_or_else(|| missing("status"))?;
        let record = FileRecord {
            path: paths.value(index).to_owned(),
            size_bytes: sizes[index],
            modified_at: modified.value(index).div_euclid(1_000_000),
            sha256: optional(&hashes, index),
            rows: counts[index],
            status,
            duplicate_of: optional(&duplicates, index),
            dialect: optional(&dialects, index),
        };
        records.push((ids.value(index).to_owned(), record));
    }
    Ok(records)
}

/// The column `name` of `batch` as text.
fn text(batch: &RecordBatch, name: &str) -> Result<StringArray, RawError> {
    let column = batch.column_by_name(name).ok_or_else(|| missing(name))?;
    let column = cast(column, &DataType::Utf8).map_err(unreadable)?;
    Ok(column.as_string::<i32>().clone())
}

/// The column `name` of `batch` as numbers.
fn number(batch: &RecordBatch, name: &str) -> Result<Vec<i64>, RawError> {
    let column = batch.column_by_name(name).ok_or_else(|| missing(name))?;
    let column = cast(column, &DataType::Int64).map_err(unreadable)?;
    Ok(column.as_primitive::<Int64Type>().values().to_vec())
}

/// A failure to read `mergus.load_files`.
fn unreadable(error: ArrowError) -> RawError {
    RawError::Registry(AdapterError::Storage(Box::new(error)))
}

/// `mergus.load_files` read without the column `name`, or with a value it never holds.
fn missing(name: &str) -> RawError {
    unreadable(ArrowError::SchemaError(format!(
        "`mergus.load_files` has no valid column `{name}`"
    )))
}
