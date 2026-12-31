//! Reading the load registry, `mergus.loads` (MG-REQ-0514): the last load of a table and the
//! loads recorded, which tell finished loads from unfinished ones (MG-REQ-0418.2).

use std::collections::BTreeSet;

use arrow::array::{Array, AsArray};
use arrow::compute::cast;
use arrow::datatypes::TimestampMicrosecondType;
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
}

/// The loads of one table recorded in `mergus.loads`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableLoads {
    /// The row with the greatest `started_at`, then the greatest `load_id`; `None` when no
    /// load of the table is recorded.
    pub last: Option<LastLoad>,
    /// The id of every recorded load of the table, finished or failed; a load id of
    /// `__changes` that is not here is unfinished (MG-REQ-0418.2).
    pub recorded: BTreeSet<String>,
    /// The id of every load of the table recorded `ok`: the only ones readers see
    /// (MG-REQ-0518.1).
    pub ok: BTreeSet<String>,
    /// When the last `compare` of the table ran: the latest non-NULL `deletes_checked_at`
    /// (MG-REQ-0415.3).
    pub deletes_checked_at: Option<Timestamp>,
    /// The `started_at`, in microseconds, and the id of each load recorded `ok`, sorted: the
    /// order of the loads of a file table (MG-REQ-0457.2).
    pub ok_order: Vec<(i64, String)>,
}

impl TableLoads {
    /// Adds the recorded load `row`, `ok` or not, started at `at`.
    fn add(&mut self, row: &LastLoad, ok: bool, at: i64) {
        self.recorded.insert(row.load_id.clone());
        if ok {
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
    for batch in rows {
        let batch = batch.map_err(unreadable)?;
        let text = |name: &str| {
            batch
                .column_by_name(name)
                .and_then(|column| column.as_string_opt::<i32>().cloned())
                .ok_or_else(|| missing(name))
        };
        let (ids, marks, results) = (text("load_id")?, text("watermark_after")?, text("result")?);
        let started = times(&batch, "started_at")?;
        let checked = times(&batch, "deletes_checked_at")?;
        for index in 0..batch.num_rows() {
            let row = LastLoad {
                load_id: ids.value(index).to_owned(),
                watermark_after: (!marks.is_null(index)).then(|| marks.value(index).to_owned()),
                deletes_checked_at: checked[index],
            };
            let at = started[index].map_or(i64::MIN, micros);
            loads.add(&row, results.value(index) == "ok", at);
            if last
                .as_ref()
                .is_none_or(|(known, load)| (at, &row.load_id) > (*known, &load.load_id))
            {
                last = Some((at, row));
            }
        }
    }
    loads.last = last.map(|(_, load)| load);
    loads.ok_order.sort();
    Ok(loads)
}

/// The timestamps of the column `name` of `batch`.
fn times(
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
