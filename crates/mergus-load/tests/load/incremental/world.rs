//! The store of one world, which outlives the processes that load it.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use arrow::array::{Array, AsArray, BooleanArray, RecordBatch, RecordBatchReader};
use arrow::compute::{concat_batches, filter_record_batch, take_record_batch};
use arrow::datatypes::{DataType, Int64Type};
use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_load::{
    LOADS, LoadError, LoadOutcome, Stores, TableLoad, TableLoads, load_table, table_loads,
};
use mergus_ports::Timestamp;
use mergus_project::Source;
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::{AttachedSource, DeclaredTable};

use serde_json::json;

use crate::incremental::fixture::{DAY_ONE, HOUR, declared, source};
use crate::incremental::memory::Memory;

/// The store, which outlives a process, and the clock of the world.
pub struct World {
    pub store: Memory,
    pub clock: SimClock,
    pub random: SimRandom,
}

#[cfg(test)]
impl World {
    pub fn new() -> Self {
        Self::seeded(1, 7)
    }

    /// A world whose clock and random numbers take the seeds `clock` and `random`.
    pub fn seeded(clock: u64, random: u64) -> Self {
        Self {
            store: Memory::default(),
            clock: SimClock::new(
                clock,
                Timestamp::from_unix_nanos(i128::from(DAY_ONE + 12 * HOUR) * 1_000),
                ClockFaults::default(),
            ),
            random: SimRandom::new(random),
        }
    }

    pub fn version(&self) -> Option<VersionRef> {
        version(self.store.commits())
    }

    /// Loads `table` of `source` from `attached` in a process that crashes after `crash`
    /// commits; `None` never crashes.
    pub fn load(
        &mut self,
        attached: &mut AttachedSource,
        source: &Source,
        table: &DeclaredTable,
        chunk: Option<u32>,
        crash: Option<usize>,
    ) -> Result<LoadOutcome, LoadError> {
        let left = crash.map(|left| Arc::new(AtomicUsize::new(left)));
        self.store.crash = left;
        let load = TableLoad {
            source,
            table,
            chunk_rows: chunk.and_then(NonZeroU32::new),
            version: self.version(),
            pii_key: None,
        };
        let mut stores = Stores {
            store: &mut self.store,
            clock: &self.clock,
            random: &self.random,
            cancel: None,
            witness: None,
        };
        let outcome = load_table(&mut stores, attached, &load);
        self.store.crash = None;
        self.clock.advance(Duration::from_secs(60));
        outcome
    }

    /// The rows of `__changes` readers see, sorted by key, then `_deleted`, then amount.
    pub fn changes(&self, table: &DeclaredTable) -> RecordBatch {
        self.finished(table).unwrap()
    }

    /// The rows of `__changes` readers see, those of the loads recorded `ok` (MG-REQ-0518.1),
    /// sorted, or `None` while the table does not exist, as before a load wrote a row to it.
    pub fn finished(&self, table: &DeclaredTable) -> Option<RecordBatch> {
        let version = self.version()?;
        let changes = self.table_at(&table.raw("erp").changes, &version)?;
        let loads = table_loads(&self.store, &version, "erp", &table.name);
        let ok = loads.map(|loads| loads.ok).unwrap_or_default();
        let kept: BooleanArray = texts(&changes, "_load_id")
            .iter()
            .map(|id| id.as_ref().map(|id| ok.contains(id)))
            .collect();
        Some(sorted(&filter_record_batch(&changes, &kept).unwrap()))
    }

    /// The rows of `table` at `version`, or `None` while it does not exist.
    fn table_at(&self, table: &str, version: &VersionRef) -> Option<RecordBatch> {
        let stream = self.store.read_at(table, version).ok()?;
        let schema = stream.schema();
        let batches: Vec<RecordBatch> = stream.map(Result::unwrap).collect();
        Some(concat_batches(&schema, &batches).unwrap())
    }

    /// Every row of `__changes`, finished or not, sorted.
    pub fn every_change(&self) -> RecordBatch {
        self.recorded_changes().unwrap()
    }

    /// Every row of `__changes`, finished or not, sorted, or `None` while the table does not
    /// exist.
    pub fn recorded_changes(&self) -> Option<RecordBatch> {
        let table = declared(&source(json!({})));
        self.finished(&table)
            .map(|_| sorted(&self.store.latest("raw.erp__sales__changes")))
    }

    /// The current rows, sorted.
    pub fn current(&self) -> RecordBatch {
        sorted(&self.store.latest("raw.erp__sales"))
    }

    /// The loads of `sales` recorded.
    pub fn loads(&self) -> TableLoads {
        table_loads(&self.store, &self.version().unwrap(), "erp", "sales").unwrap()
    }

    /// Whether a load left its mark in `mergus.loads`.
    pub fn has_marks(&self) -> bool {
        self.version()
            .is_some_and(|version| self.store.read_at(LOADS, &version).is_ok())
    }

    /// Every row of `mergus.loads`.
    pub fn registry(&self) -> RecordBatch {
        self.store.latest(LOADS)
    }
}

#[cfg(test)]
fn version(commits: usize) -> Option<VersionRef> {
    (commits > 0).then(|| VersionRef::new(commits.to_string()))
}

#[cfg(test)]
/// `rows` sorted by `sale_id`, `_deleted` and `amount`.
pub fn sorted(rows: &RecordBatch) -> RecordBatch {
    let rows = concat_batches(&rows.schema(), [rows]).unwrap();
    let mut order: Vec<usize> = (0..rows.num_rows()).collect();
    let ids = ints(&rows, "sale_id");
    let amounts = ints(&rows, "amount");
    let deleted = flags(&rows, "_deleted");
    order.sort_by_key(|&row| (ids[row], deleted[row], amounts[row]));
    let indices = arrow::array::UInt32Array::from_iter_values(order.iter().map(|&row| row as u32));
    take_record_batch(&rows, &indices).unwrap()
}

#[cfg(test)]
pub fn ints(batch: &RecordBatch, column: &str) -> Vec<i64> {
    let column = batch.column_by_name(column).unwrap();
    column.as_primitive::<Int64Type>().values().to_vec()
}

#[cfg(test)]
pub fn flags(batch: &RecordBatch, column: &str) -> Vec<bool> {
    let column = batch.column_by_name(column).unwrap().as_boolean();
    column.iter().map(|value| value.unwrap()).collect()
}

#[cfg(test)]
pub fn texts(batch: &RecordBatch, column: &str) -> Vec<Option<String>> {
    let mut column = batch.column_by_name(column).unwrap().clone();
    if let DataType::Timestamp(..) = column.data_type() {
        column = arrow::compute::cast(&column, &DataType::Int64).unwrap();
    }
    let column = arrow::compute::cast(&column, &DataType::Utf8).unwrap();
    column
        .as_string::<i32>()
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

#[cfg(test)]
/// `(sale_id, amount, _deleted)` of each row of `batch`.
pub fn versions(batch: &RecordBatch) -> Vec<(i64, i64, bool)> {
    let ids = ints(batch, "sale_id");
    let amounts = ints(batch, "amount");
    let deleted = flags(batch, "_deleted");
    (0..batch.num_rows())
        .map(|row| (ids[row], amounts[row], deleted[row]))
        .collect()
}
