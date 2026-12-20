//! A simulated gold: versioned tables of integers in memory, shared by the runs that open
//! it. Each run opens its own [`SimGold`], whose calls take the steps of its crash, wait for
//! its turn when runs interleave, and fail where the seed puts a DuckLake catalog error.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use arrow::array::{Array, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    Versioning, WriteMode,
};
use mergus_contracts::canonical_json;
use mergus_sim::SimCrash;
use serde_json::json;

use crate::invariants::turns::Seat;

/// The rows of every table at one version.
pub type Contents = BTreeMap<String, Vec<i64>>;

/// The versions committed so far, the first being version 1, and those expired.
#[derive(Debug, Default)]
pub struct Lake {
    versions: Vec<Contents>,
    expired: BTreeSet<usize>,
}

/// A lake shared by every run of a world.
#[derive(Clone, Debug, Default)]
pub struct SharedLake(Arc<Mutex<Lake>>);

impl SharedLake {
    /// How many versions were committed.
    pub fn committed(&self) -> usize {
        self.0.lock().unwrap().versions.len()
    }

    /// The rows of every table at `version`, if it was committed.
    pub fn at(&self, version: &str) -> Option<Contents> {
        let index: usize = version.parse().ok()?;
        let lake = self.0.lock().unwrap();
        index
            .checked_sub(1)
            .and_then(|at| lake.versions.get(at))
            .cloned()
    }
}

/// Where a [`SimGold`] fails: the call whose name is `call` fails, as a DuckLake catalog
/// error would, and `stale_pin` pins every table at the version before the commit, a defect
/// INV-01 must stop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoldFaults {
    pub call: Option<String>,
    pub stale_pin: bool,
}

/// One run's session on the shared lake.
pub struct SimGold {
    lake: SharedLake,
    staged: Vec<(String, WriteMode, Vec<i64>)>,
    crash: Arc<SimCrash>,
    seat: Option<Seat>,
    faults: GoldFaults,
}

impl SimGold {
    pub fn new(lake: &SharedLake, crash: &Arc<SimCrash>, seat: Option<Seat>) -> Self {
        Self {
            lake: lake.clone(),
            staged: Vec::new(),
            crash: Arc::clone(crash),
            seat,
            faults: GoldFaults::default(),
        }
    }

    pub fn with_faults(mut self, faults: GoldFaults) -> Self {
        self.faults = faults;
        self
    }

    /// Takes one step for the call `what`: its turn, then the crash, then the fault.
    fn call(&self, what: &str) -> Result<Option<crate::invariants::turns::Turn>, AdapterError> {
        let turn = self.seat.as_ref().map(|seat| seat.turn(what));
        self.crash
            .enter(what)
            .map_err(|error| AdapterError::Storage(Box::new(error)))?;
        let name = what.split(' ').next().unwrap_or(what);
        if self.faults.call.as_deref() == Some(name) {
            return Err(AdapterError::Storage(
                format!("simulated DuckLake catalog error on {what}").into(),
            ));
        }
        Ok(turn)
    }
}

impl StorageAdapter for SimGold {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: true,
            concurrent_clients: true,
            exact_types: vec![
                arrow::datatypes::DataType::Int64,
                arrow::datatypes::DataType::Utf8,
            ],
            write_modes: vec![WriteMode::Replace, WriteMode::Append],
        }
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let _turn = self.call(&format!("write {table}"))?;
        let mut rows = Vec::new();
        for batch in data {
            let batch = batch?;
            let column = batch.column(0);
            let values = column
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| AdapterError::Storage("not a BIGINT column".into()))?;
            rows.extend(values.iter().flatten());
        }
        self.staged.push((table.to_owned(), mode, rows));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let _turn = self.call("commit")?;
        let mut lake = self.lake.0.lock().unwrap();
        let mut next = lake.versions.last().cloned().unwrap_or_default();
        for (table, mode, rows) in self.staged.drain(..) {
            let held = next.entry(table).or_default();
            if mode != WriteMode::Append {
                held.clear();
            }
            held.extend(rows);
        }
        lake.versions.push(next);
        Ok(VersionRef::new(lake.versions.len().to_string()))
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        let _turn = self.call(&format!("pin {table}"))?;
        let pinned = if self.faults.stale_pin {
            let at: u64 = version.as_str().parse().unwrap_or(0);
            at.saturating_sub(1).to_string()
        } else {
            version.as_str().to_owned()
        };
        let recipe = json!({"format": "ducklake", "table": table, "version": pinned});
        Ok(PinRecipe::new(canonical_json(&recipe)))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let _turn = self.call(&format!("read {table}"))?;
        let unavailable = || AdapterError::VersionUnavailable {
            table: table.to_owned(),
            version: version.clone(),
        };
        let index: usize = version.as_str().parse().map_err(|_| unavailable())?;
        let lake = self.lake.0.lock().unwrap();
        if lake.expired.contains(&index) {
            return Err(unavailable());
        }
        let contents = index
            .checked_sub(1)
            .and_then(|at| lake.versions.get(at))
            .ok_or_else(unavailable)?;
        Ok(stream(contents.get(table).cloned().unwrap_or_default()))
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        let _turn = self.call("expire")?;
        let mut lake = self.lake.0.lock().unwrap();
        let last = lake.versions.len();
        let live: BTreeSet<usize> = retention
            .live
            .iter()
            .filter_map(|version| version.as_str().parse().ok())
            .collect();
        let expired = (1..last).filter(|index| !live.contains(index));
        lake.expired.extend(expired);
        Ok(())
    }
}

/// A stream of one `BIGINT` column `n` holding `rows`, in batches of at most two rows, as
/// a table of several files.
pub fn stream(rows: Vec<i64>) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let batches: Vec<_> = rows
        .chunks(2)
        .map(|chunk| {
            RecordBatch::try_new(
                Arc::clone(&schema),
                vec![Arc::new(Int64Array::from(chunk.to_vec()))],
            )
        })
        .collect();
    Box::new(RecordBatchIterator::new(batches, schema))
}

/// The rows of `stream`, in order.
pub fn rows(stream: BatchStream) -> Result<Vec<i64>, String> {
    let mut rows = Vec::new();
    for batch in stream {
        let batch = batch.map_err(|error| error.to_string())?;
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or("not a BIGINT column")?;
        rows.extend(values.iter().flatten());
    }
    Ok(rows)
}
