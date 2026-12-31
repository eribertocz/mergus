//! The marks of the loads, `mergus.loads` of the store (MG-REQ-0542): one row for each load,
//! written in the commit of its last rows, so that no moment has one without the other.

use std::fmt::Write as _;
use std::sync::Arc;

use arrow::array::{
    ArrayRef, Int64Array, RecordBatch, RecordBatchIterator, StringArray, TimestampMicrosecondArray,
};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef, TimeUnit};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, StorageAdapter, VersionRef, WriteMode};
use mergus_ports::{Clock, Random, Timestamp};

use mergus_security::Witness;

use crate::leak::check_marks;

/// The table of the marks of the loads.
pub const LOADS: &str = "mergus.loads";

/// The time zone of `started_at`.
const UTC: &str = "UTC";

/// How a load read its table: the `mode` of `mergus.loads`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadMode {
    /// Every row of the table.
    Full,
    /// The rows from the last watermark.
    Incremental,
    /// A source with `raw = false`: nothing was written to raw (MG-REQ-0517.1). Only
    /// operations has the row of such a load.
    RawOff,
}

impl LoadMode {
    /// The value of the mode in `mergus.loads`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Incremental => "incremental",
            Self::RawOff => "raw_off",
        }
    }
}

/// How a load ended: the `result` of `mergus.loads`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadResult {
    /// The load was written.
    Ok,
    /// The load failed (MG-REQ-0514.1).
    Failed,
}

impl LoadResult {
    /// The value of the result in `mergus.loads`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }
}

/// One row of `mergus.loads` (MG-REQ-0514).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadRecord {
    /// The load's id, a UUID version 7 from [`new_load_id`].
    pub load_id: String,
    /// The source's name.
    pub source: String,
    /// The declared table's name.
    pub table: String,
    /// How the table was read.
    pub mode: LoadMode,
    /// The rows read; 0 for a failed load.
    pub rows: i64,
    /// The incremental column's value the load started from, in text; `None` without one.
    pub watermark_before: Option<String>,
    /// The bound of the load (MG-REQ-0465), in text, where the next one starts; equal to
    /// `watermark_before` when the load failed.
    pub watermark_after: Option<String>,
    /// The load's `_extracted_at`.
    pub started_at: Timestamp,
    /// Milliseconds from `started_at` to the end of the load's commit.
    pub duration_ms: i64,
    /// How the load ended.
    pub result: LoadResult,
    /// The `MG-####` code of a failed load.
    pub error_code: Option<String>,
    /// This load's `started_at` when it ran a `compare`, else `None`; the last compare of a
    /// table is the latest non-NULL value of its rows (MG-REQ-0415.3).
    pub deletes_checked_at: Option<Timestamp>,
}

/// Writes `record` through `store`, for the commit of the last rows of its load
/// (MG-REQ-0542.1), checked first for a secret value `witness` saw (MG-REQ-0145). It takes the
/// place of the row of its load at the version `known`, when it is given.
pub(crate) fn write_record(
    store: &mut dyn StorageAdapter,
    witness: Option<&Witness>,
    (record, known): (&LoadRecord, Option<&VersionRef>),
) -> Result<(), AdapterError> {
    let batch = row(record).map_err(|error| AdapterError::Storage(Box::new(error)))?;
    check_marks(witness, LOADS, &batch)?;
    let stream = |batch: RecordBatch| {
        let schema = batch.schema();
        Box::new(RecordBatchIterator::new([Ok(batch)], schema))
    };
    match known {
        None => store.write(LOADS, WriteMode::Append, stream(batch)),
        Some(version) => {
            let key = ["load_id".to_owned()];
            let replaced = stream(batch.clone());
            store.write_rows(LOADS, Some(version), &key, replaced, stream(batch))
        }
    }
}

/// [`write_record`] of a load that failed, in a commit of its own (MG-REQ-0542.1).
pub(crate) fn record_load(
    store: &mut dyn StorageAdapter,
    witness: Option<&Witness>,
    record: &LoadRecord,
) -> Result<VersionRef, AdapterError> {
    write_record(store, witness, (record, None))?;
    store.commit()
}

/// The schema of `mergus.loads`, in the order of MG-REQ-0514.
fn schema() -> SchemaRef {
    let text = |name: &str, nullable: bool| Field::new(name, DataType::Utf8, nullable);
    Arc::new(Schema::new(vec![
        text("load_id", false),
        text("connection", false),
        text("table", false),
        text("mode", false),
        Field::new("rows", DataType::Int64, false),
        text("watermark_before", true),
        text("watermark_after", true),
        Field::new("started_at", utc(), false),
        Field::new("duration_ms", DataType::Int64, false),
        text("result", false),
        text("error_code", true),
        Field::new("deletes_checked_at", utc(), true),
    ]))
}

/// `record` as a batch of one row of `mergus.loads`.
pub(crate) fn row(record: &LoadRecord) -> Result<RecordBatch, ArrowError> {
    let text = |value: &str| Arc::new(StringArray::from(vec![value])) as ArrayRef;
    let optional =
        |value: &Option<String>| Arc::new(StringArray::from(vec![value.clone()])) as ArrayRef;
    let started =
        TimestampMicrosecondArray::from(vec![micros(record.started_at)]).with_timezone(UTC);
    let checked = TimestampMicrosecondArray::from(vec![record.deletes_checked_at.map(micros)])
        .with_timezone(UTC);
    RecordBatch::try_new(
        schema(),
        vec![
            text(&record.load_id),
            text(&record.source),
            text(&record.table),
            text(record.mode.name()),
            Arc::new(Int64Array::from(vec![record.rows])),
            optional(&record.watermark_before),
            optional(&record.watermark_after),
            Arc::new(started),
            Arc::new(Int64Array::from(vec![record.duration_ms])),
            text(record.result.name()),
            optional(&record.error_code),
            Arc::new(checked),
        ],
    )
}

/// The type of `started_at`: a `TIMESTAMPTZ` in UTC.
pub(crate) fn utc() -> DataType {
    DataType::Timestamp(TimeUnit::Microsecond, Some(UTC.into()))
}

/// A new load id: a UUID version 7, lowercase with hyphens, from the time of `clock` and the
/// bits of `random` (MG-REQ-0514).
#[must_use]
pub fn new_load_id(clock: &dyn Clock, random: &dyn Random) -> String {
    load_id_at(millis_of(clock), random)
}

/// [`new_load_id`], greater than `last`, the greatest id recorded for the table, also when
/// the clock went back since: the unfinished load of a table is the one after it.
pub(crate) fn load_id_after(clock: &dyn Clock, random: &dyn Random, last: &str) -> String {
    let digits: String = last
        .chars()
        .filter(|digit| *digit != '-')
        .take(12)
        .collect();
    let last = u64::from_str_radix(&digits, 16).unwrap_or(0);
    load_id_at(millis_of(clock).max(last.saturating_add(1)), random)
}

/// The time of `clock` in milliseconds since the epoch, within the 48 bits of a load id.
fn millis_of(clock: &dyn Clock) -> u64 {
    let millis = clock.now().unix_nanos().div_euclid(1_000_000);
    u64::try_from(millis.clamp(0, 0xFFFF_FFFF_FFFF)).unwrap_or(0)
}

/// The load id of the time `millis` with the bits of `random`.
fn load_id_at(millis: u64, random: &dyn Random) -> String {
    let mut bytes = [0_u8; 16];
    random.fill(&mut bytes[6..]);
    bytes[..6].copy_from_slice(&millis.to_be_bytes()[2..]);
    bytes[6] = 0x70 | (bytes[6] & 0x0F);
    bytes[8] = 0x80 | (bytes[8] & 0x3F);
    let mut id = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        // Writing to a `String` cannot fail.
        let _ = write!(id, "{byte:02x}");
    }
    id
}

/// `at` in microseconds since the epoch, saturated to the range of `i64`.
pub(crate) fn micros(at: Timestamp) -> i64 {
    let micros = at.unix_nanos().div_euclid(1_000);
    i64::try_from(micros).unwrap_or(if micros < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use mergus_sim::{ClockFaults, SimClock, SimRandom};

    use super::*;

    /// A load of a clock that went back has an id after the last one all the same
    /// (MG-REQ-0418.2).
    #[test]
    fn mg_req_0514_a_load_id_is_after_the_last() {
        let clock = |hours: i128| {
            let at = Timestamp::from_unix_nanos(hours * 3_600_000_000_000);
            SimClock::new(1, at, ClockFaults::default())
        };
        let random = SimRandom::new(3);
        let last = new_load_id(&clock(400_000), &random);
        for hours in [399_999, 400_000, 400_001] {
            let id = load_id_after(&clock(hours), &random, &last);
            assert!(id > last, "{id} {last}");
        }
        assert!(load_id_after(&clock(1), &random, "") < last);
    }
}
