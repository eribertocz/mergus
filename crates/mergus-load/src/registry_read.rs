//! Reading the load registry, `mergus.loads` (MG-REQ-0514): the last load of a table and the
//! loads recorded, in the order they reached the store.

use std::collections::BTreeSet;

use arrow::array::{Array, AsArray};
use arrow::compute::cast;
use arrow::datatypes::{Int64Type, TimestampMicrosecondType};
use arrow::error::ArrowError;
use mergus_adapter::{AdapterError, BatchStream, StorageAdapter, VersionRef};
use mergus_ports::Timestamp;
use mergus_source::DeclaredTable;

use crate::RawError;
use crate::raw_reads::{columns_at, of_table};
use crate::registry::{LOADS, micros, utc};

/// The last recorded load of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastLoad {
    /// Its load id.
    pub load_id: String,
    /// Its `watermark_after`, where the next load starts.
    pub watermark_after: Option<String>,
    /// Its `deletes_checked_at`: its `started_at` when it ran a `compare`, else `None`.
    pub deletes_checked_at: Option<Timestamp>,
    /// The rows it read.
    pub rows: i64,
    /// Whether it ended well.
    pub ok: bool,
    /// The code of its error, when it failed with one.
    pub error_code: Option<String>,
}

/// The loads of one table recorded in `mergus.loads`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableLoads {
    /// The load that ended last, then the one of the greatest `load_id`; `None` when no load of
    /// the table is recorded. The end counts, not the start: of two loads that overlap, the one
    /// that reached the store last left its rows.
    pub last: Option<LastLoad>,
    /// The id of every recorded load of the table, `ok` or `failed`.
    pub recorded: BTreeSet<String>,
    /// The id of every load of the table recorded `ok`: the only ones readers see
    /// (MG-REQ-0518.1).
    pub ok: BTreeSet<String>,
    /// When the last `compare` of the table ran: the latest non-NULL `deletes_checked_at`
    /// (MG-REQ-0415.3).
    pub deletes_checked_at: Option<Timestamp>,
    /// The end, in microseconds, and the id of each load recorded `ok`, sorted: the order in
    /// which the loads reached the store (MG-REQ-0457.2).
    pub ok_order: Vec<(i64, String)>,
    /// When the first of the loads that failed since the last one that ended well began: since
    /// when the table fails (MG-REQ-0754.3); `None` when its last load ended well.
    pub failing_since: Option<Timestamp>,
}

impl TableLoads {
    /// When the last load that ended well did; `None` before one.
    #[must_use]
    pub fn loaded_at(&self) -> Option<Timestamp> {
        let (at, _) = self.ok_order.last()?;
        Some(Timestamp::from_unix_nanos(i128::from(*at) * 1_000))
    }

    /// Adds the recorded load `row`, `ok` or not, ended at `at`.
    fn add(&mut self, row: &LastLoad, at: i64) {
        self.recorded.insert(row.load_id.clone());
        if row.ok {
            self.ok.insert(row.load_id.clone());
            self.ok_order.push((at, row.load_id.clone()));
        }
        if row.deletes_checked_at > self.deletes_checked_at {
            self.deletes_checked_at = row.deletes_checked_at;
        }
    }
}

/// The loads of `table` of `source` recorded in `mergus.loads` at `version`, whatever order the
/// rows are read in.
///
/// # Errors
///
/// Returns [`RawError::Registry`] when `mergus.loads` cannot be read at `version`.
pub fn table_loads(
    store: &dyn StorageAdapter,
    version: &VersionRef,
    source: &str,
    table: &str,
) -> Result<TableLoads, RawError> {
    let of_table = of_table(source, table).map_err(unreadable)?;
    let rows = store.read_rows_at(LOADS, version, &of_table);
    loads_in(rows.map_err(RawError::Registry)?)
}

/// The loads that the next one of `table` goes on from: those recorded at `version` of `store`,
/// none before `mergus.loads` exists. When the store has no rows of theirs under the name of the
/// table, as one that another store than this one was renamed for, it is read whole again: only
/// what they are called is kept. The current table says so, and not its changes: a load writes it
/// only when it ends, so one that a crash stopped goes on as it began.
///
/// # Errors
///
/// Fails as [`table_loads`] does.
pub(crate) fn loads_of(
    store: &dyn StorageAdapter,
    version: &VersionRef,
    source: &str,
    table: &DeclaredTable,
) -> Result<TableLoads, RawError> {
    let loads = match table_loads(store, version, source, &table.name) {
        Err(RawError::Registry(AdapterError::VersionUnavailable { .. })) => TableLoads::default(),
        loads => loads?,
    };
    if loads.ok.is_empty() || columns_at(store, &table.raw().current, Some(version))?.is_some() {
        return Ok(loads);
    }
    Ok(TableLoads {
        recorded: loads.recorded,
        ..TableLoads::default()
    })
}

/// The loads of the one table whose rows of `mergus.loads` are `rows`.
///
/// # Errors
///
/// Returns [`RawError::Registry`] when they cannot be read.
pub(crate) fn loads_in(rows: BatchStream) -> Result<TableLoads, RawError> {
    let mut loads = TableLoads::default();
    let mut last: Option<(i64, LastLoad)> = None;
    let mut failed = Vec::new();
    for batch in rows {
        let batch = batch.map_err(unreadable)?;
        let text = |name: &str| {
            batch
                .column_by_name(name)
                .and_then(|column| column.as_string_opt::<i32>().cloned())
                .ok_or_else(|| missing(name))
        };
        let (ids, marks, results) = (text("load_id")?, text("watermark_after")?, text("result")?);
        let codes = text("error_code")?;
        let started = times(&batch, "started_at")?;
        let checked = times(&batch, "deletes_checked_at")?;
        let integer = |name: &str| {
            let column = batch.column_by_name(name);
            let column = column.and_then(|column| column.as_primitive_opt::<Int64Type>().cloned());
            column.ok_or_else(|| missing(name))
        };
        let (rows, duration) = (integer("rows")?, integer("duration_ms")?);
        for index in 0..batch.num_rows() {
            let row = LastLoad {
                load_id: ids.value(index).to_owned(),
                watermark_after: (!marks.is_null(index)).then(|| marks.value(index).to_owned()),
                deletes_checked_at: checked[index],
                rows: rows.value(index),
                ok: results.value(index) == "ok",
                error_code: (!codes.is_null(index)).then(|| codes.value(index).to_owned()),
            };
            let took = duration.value(index).saturating_mul(1_000);
            let at = started[index].map_or(i64::MIN, |at| micros(at).saturating_add(took));
            loads.add(&row, at);
            if let (false, Some(started)) = (row.ok, started[index]) {
                failed.push((at, started));
            }
            let newer =
                |(known, load): &(i64, LastLoad)| (at, &row.load_id) > (*known, &load.load_id);
            if last.as_ref().is_none_or(newer) {
                last = Some((at, row));
            }
        }
    }
    loads.last = last.map(|(_, load)| load);
    loads.ok_order.sort();
    loads.failing_since = failing_since(&loads, &failed);
    Ok(loads)
}

/// Since when the table of `loads` fails, whose loads that did not end well are `failed`, each when
/// it ended and when it began; `None` when its last one ended well.
fn failing_since(loads: &TableLoads, failed: &[(i64, Timestamp)]) -> Option<Timestamp> {
    if loads.last.as_ref().is_none_or(|last| last.ok) {
        return None;
    }
    let ended = loads.ok_order.last().map(|(at, _)| *at);
    let after = failed.iter().filter(|(at, _)| Some(*at) > ended);
    after.map(|(_, started)| *started).min()
}

/// The timestamps of the column `name` of `batch`.
pub(crate) fn times(
    batch: &arrow::array::RecordBatch,
    name: &str,
) -> Result<Vec<Option<Timestamp>>, RawError> {
    let column = batch.column_by_name(name).ok_or_else(|| missing(name))?;
    let column = cast(column, &utc()).map_err(unreadable)?;
    let column = column.as_primitive::<TimestampMicrosecondType>();
    Ok(column
        .iter()
        .map(|at| at.map(|at| Timestamp::from_unix_nanos(i128::from(at) * 1_000)))
        .collect())
}

/// A failure to read `mergus.loads`.
pub(crate) fn unreadable(error: ArrowError) -> RawError {
    RawError::Registry(AdapterError::Storage(Box::new(error)))
}

/// `mergus.loads` read without the column `name`.
fn missing(name: &str) -> RawError {
    unreadable(ArrowError::SchemaError(format!("no column `{name}`")))
}
