// size: one port: the real store of a world and the adapter that takes its turns and faults
//! Gold on the real database (MG-REQ-0128): the DuckLake adapter on DuckDB and its DuckLake
//! extension, in a scratch directory of the world.
//!
//! One connection holds the catalog attached, under a name of the world's own: DuckDB does
//! not share a catalog file between two databases of one process. Worlds take their
//! connection from a pool, so DuckDB and its extension load once per connection, not once per
//! seed. Each run reaches it through a `Database` of its
//! own, wrapped in the faults of the run at the port: its crash ([`CrashingDatabase`]) and
//! the DuckLake catalog errors its seed draws ([`SimDuckLake`]). A run's staging tables are
//! its own, as on a connection of its own, and when the run's connection is dropped, as by a
//! process that dies, what it did not commit is rolled back and its staging tables go. Runs
//! that interleave take turns call by call: one call of the adapter holds the turn to its
//! end, so no transaction of one run sees a statement of another.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arrow::array::{Array, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    WriteMode,
};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, Left, latest_snapshot};
use mergus_contracts::canonical_json;
use mergus_ports::{Clock, DuckLakeCatalog};
use mergus_publish::PublicationStore;
use mergus_sim::{CrashingDatabase, DuckLakeFaults, Rate, SimCrash, SimDuckLake};
use serde_json::json;

use crate::differential::real::{Scratch, scratch};
use crate::scenarios::connection::{
    RunDatabase, STAGE, Shared, give_back, locked, read_tables, take,
};
use crate::scenarios::turns::{Seat, Turn};

/// The rows of every table at one version.
pub type Contents = BTreeMap<String, Vec<i64>>;

/// The number of the next lake, which names its catalog on the connection it takes.
static LAKES: AtomicU64 = AtomicU64::new(0);

/// What every commit of the world's runs held, by snapshot, read as it committed, before
/// any expiry; and the tables they wrote.
#[derive(Clone, Debug, Default)]
struct History {
    versions: Arc<Mutex<BTreeMap<usize, Contents>>>,
    tables: Arc<Mutex<BTreeSet<String>>>,
}

fn locked_map<T>(map: &Mutex<T>) -> MutexGuard<'_, T> {
    map.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The gold of a world: a DuckLake catalog in a scratch directory.
pub struct Lake {
    inner: Arc<Inner>,
    _dir: Scratch,
}

/// What the runs of a world share: its connection, its catalog and what each commit held.
struct Inner {
    shared: Shared,
    catalog: DuckLakeCatalog,
    clock: Arc<dyn Clock>,
    runs: AtomicU64,
    history: History,
    /// Whether each commit is read as it commits, for scenarios that read expired versions.
    record: bool,
}

impl Inner {
    /// The `Database` of a new run, before its faults.
    fn database(&self) -> RunDatabase {
        let run = self.runs.fetch_add(1, Ordering::SeqCst);
        RunDatabase {
            shared: Arc::clone(&self.shared),
            alias: self.catalog.alias.clone(),
            stage: format!("{STAGE}{}_r{run}_", self.catalog.alias),
        }
    }

    /// The rows each table written so far holds at `version`, read without fault.
    fn contents(&self, version: &VersionRef) -> Contents {
        let tables: Vec<String> = locked_map(&self.history.tables).iter().cloned().collect();
        let Ok(at) = version.as_str().parse::<i64>() else {
            return Contents::new();
        };
        // One query for every table, or one per table when some did not exist at `version`.
        read_tables(&self.shared, &self.catalog.alias, &tables, at).unwrap_or_else(|| {
            tables
                .iter()
                .filter_map(|table| {
                    read_tables(
                        &self.shared,
                        &self.catalog.alias,
                        std::slice::from_ref(table),
                        at,
                    )
                })
                .flatten()
                .collect()
        })
    }

    /// Records what the snapshot `version` holds, read as it committed.
    fn record(&self, version: &VersionRef) {
        let contents = self.contents(version);
        let at: usize = version.as_str().parse().unwrap();
        locked_map(&self.history.versions).insert(at, contents);
    }

    /// The newest snapshot the catalog committed, 0 before the first.
    fn committed(&self) -> usize {
        let mut connection = locked(&self.shared);
        let latest = latest_snapshot(connection.as_mut(), &self.catalog.alias).unwrap();
        usize::try_from(latest.unwrap_or(0)).unwrap()
    }
}

impl Drop for Lake {
    /// Detaches the catalog, before its directory goes, and gives the connection back only
    /// when it carries nothing of this world: no catalog attached and no table, so that the
    /// next seed starts as on a new connection and replays exactly (MG-REQ-0198.3). The runs
    /// set no option and never `USE` another database; the loaded extension is all it keeps.
    fn drop(&mut self) {
        let shared = &self.inner.shared;
        let _ = locked(shared).detach(&self.inner.catalog.alias);
        give_back(shared);
    }
}

impl Lake {
    /// A new, empty catalog, whose snapshots `clock` dates.
    ///
    /// # Panics
    ///
    /// Panics when DuckDB or its DuckLake extension cannot be had.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        let dir = scratch("gold");
        let number = LAKES.fetch_add(1, Ordering::SeqCst);
        let catalog = DuckLakeCatalog {
            alias: format!("gold_lake_{number}"),
            metadata: dir.join("metadata.ducklake").display().to_string(),
            data_path: dir.join("data").display().to_string(),
            encrypted: false,
            writer: None,
        };
        let shared = take();
        locked(&shared)
            .attach_ducklake(&catalog, &mergus_ports::DuckLakeAccess::default())
            .unwrap();
        let inner = Inner {
            shared,
            catalog,
            clock,
            runs: AtomicU64::new(0),
            history: History::default(),
            record: false,
        };
        Self {
            inner: Arc::new(inner),
            _dir: dir,
        }
    }

    /// Reads each commit of the catalog as it commits, so that
    /// [`Lake::at`] knows the versions that expired since.
    ///
    /// # Panics
    ///
    /// Panics once a run has opened the catalog.
    pub fn record_commits(&mut self) {
        Arc::get_mut(&mut self.inner)
            .expect("no run has opened the catalog yet")
            .record = true;
    }

    /// The gold of one run: the adapter on a connection of the run, whose calls take the
    /// steps of `crash`, fail with a DuckLake catalog error at `catalog_errors` drawn from
    /// `seed`, and wait for their turn at `seat`.
    ///
    /// # Errors
    ///
    /// Fails as the adapter does when the catalog cannot be attached.
    pub fn open(
        &self,
        crash: &Arc<SimCrash>,
        seat: Option<Seat>,
        faults: GoldFaults,
        seed: u64,
    ) -> Result<Gold, AdapterError> {
        let lake = SimDuckLake::new(
            seed,
            DuckLakeFaults {
                catalog_error: faults.catalog_errors,
            },
            self.inner.database(),
        );
        let database = CrashingDatabase::new(Arc::new(lake.clone()), Arc::clone(crash));
        let turn = seat.as_ref().map(|seat| seat.turn("open"));
        let catalog = &self.inner.catalog;
        let adapter = DuckLakeAdapter::open(&database, catalog, Arc::clone(&self.inner.clock));
        drop(turn);
        Ok(Gold {
            adapter: Some(adapter?),
            seat,
            stale_pin: faults.stale_pin,
            lake,
            inner: Arc::clone(&self.inner),
        })
    }

    /// The gold of a reader that meets no fault.
    pub fn reader(&self) -> Gold {
        let never = Arc::new(SimCrash::never());
        self.open(&never, None, GoldFaults::default(), 0).unwrap()
    }

    /// The newest snapshot the catalog committed, 0 before the first.
    pub fn committed(&self) -> usize {
        self.inner.committed()
    }

    /// The connection the catalog is attached to.
    pub fn connection(&self) -> Shared {
        Arc::clone(&self.inner.shared)
    }

    /// The file of the catalog's metadata, on the real disk.
    pub fn metadata(&self) -> &str {
        &self.inner.catalog.metadata
    }

    /// The rows of every table at the snapshot `version`, as its commit left them, `None`
    /// when the catalog never committed it. A snapshot is read the first time it is asked,
    /// or as it committed when the lake is [`Lake::record_commits`]; one that expired before it was
    /// read holds no table.
    pub fn at(&self, version: &str) -> Option<Contents> {
        let at: usize = version.parse().ok()?;
        if let Some(contents) = locked_map(&self.inner.history.versions).get(&at) {
            return Some(contents.clone());
        }
        if at == 0 || at > self.committed() {
            return None;
        }
        let contents = self.inner.contents(&VersionRef::new(version));
        locked_map(&self.inner.history.versions).insert(at, contents.clone());
        Some(contents)
    }

    /// The rows of `table` at the snapshot `version`, `None` when the catalog never committed
    /// that snapshot or the table did not exist in it.
    pub fn rows_at(&self, table: &str, version: &str) -> Option<Vec<i64>> {
        self.at(version)?.get(table).cloned()
    }
}

/// Where a [`Gold`] fails: the rate of DuckLake catalog errors of its statements, and
/// `stale_pin`, which pins every table at the version before the commit, a defect INV-01
/// must stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoldFaults {
    pub catalog_errors: Rate,
    pub stale_pin: bool,
}

/// One run's gold: the real adapter, whose calls each take one turn.
pub struct Gold {
    adapter: Option<DuckLakeAdapter>,
    seat: Option<Seat>,
    stale_pin: bool,
    lake: SimDuckLake,
    inner: Arc<Inner>,
}

impl Drop for Gold {
    /// Closes the run's connection in its turn, so that it never ends a transaction of
    /// another run.
    fn drop(&mut self) {
        let turn = self.turn("close");
        drop(self.adapter.take());
        drop(turn);
    }
}

impl Gold {
    fn turn(&self, what: &str) -> Option<Turn> {
        self.seat.as_ref().map(|seat| seat.turn(what))
    }

    fn adapter(&self) -> &DuckLakeAdapter {
        self.adapter
            .as_ref()
            .expect("the adapter lives until the gold is dropped")
    }

    fn adapter_mut(&mut self) -> &mut DuckLakeAdapter {
        self.adapter
            .as_mut()
            .expect("the adapter lives until the gold is dropped")
    }

    /// The newest snapshot of the catalog, read in the run's turn.
    pub fn latest(&self) -> usize {
        let _turn = self.turn("latest");
        let latest = self.adapter().latest_snapshot().unwrap_or(None);
        usize::try_from(latest.unwrap_or(0)).unwrap()
    }

    /// Whether a DuckLake catalog error was injected.
    pub fn catalog_error(&self) -> bool {
        self.lake.injected() > 0
    }
}

impl StorageAdapter for Gold {
    fn capabilities(&self) -> Capabilities {
        self.adapter().capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let _turn = self.turn(&format!("write {table}"));
        locked_map(&self.inner.history.tables).insert(table.to_owned());
        self.adapter_mut().write(table, mode, data)
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let _turn = self.turn("commit");
        let version = self.adapter_mut().commit()?;
        if self.inner.record {
            self.inner.record(&version);
        }
        Ok(version)
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.adapter_mut().discard()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        let _turn = self.turn(&format!("pin {table}"));
        if !self.stale_pin {
            return self.adapter().pin_recipe(table, version);
        }
        self.adapter().pin_recipe(table, version)?;
        let at: u64 = version.as_str().parse().unwrap_or(0);
        let recipe = json!({
            "format": "ducklake",
            "table": table,
            "version": at.saturating_sub(1).to_string(),
        });
        Ok(PinRecipe::new(canonical_json(&recipe)))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let _turn = self.turn(&format!("read {table}"));
        self.adapter().read_at(table, version)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        let _turn = self.turn("expire");
        self.adapter_mut().expire(retention)
    }
}

impl PublicationStore for Gold {
    fn beside(&mut self, beside: Beside) {
        PublicationStore::beside(self.adapter_mut(), beside);
    }

    fn left(&self, environment: &str) -> Result<Option<Left>, AdapterError> {
        let _turn = self.turn("left");
        PublicationStore::left(self.adapter(), environment)
    }

    fn stored(&self) -> Result<BTreeMap<String, String>, AdapterError> {
        let _turn = self.turn("stored");
        PublicationStore::stored(self.adapter())
    }

    fn withdraw(&mut self, environment: &str, manifest_id: &str) -> Result<(), AdapterError> {
        let _turn = self.turn("withdraw");
        PublicationStore::withdraw(self.adapter_mut(), environment, manifest_id)
    }

    fn unchanged_since(
        &self,
        physical: &str,
        since: &VersionRef,
        version: &VersionRef,
    ) -> Result<bool, AdapterError> {
        let _turn = self.turn(&format!("unchanged {physical}"));
        PublicationStore::unchanged_since(self.adapter(), physical, since, version)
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

/// The rows of `stream`, in order of `n`.
pub fn rows(stream: BatchStream) -> Result<Vec<i64>, String> {
    let mut rows = Vec::new();
    for batch in stream {
        let batch = batch.map_err(|error| error.to_string())?;
        if batch.num_columns() == 0 {
            continue;
        }
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or("not a BIGINT column")?;
        rows.extend(values.iter().flatten());
    }
    rows.sort_unstable();
    Ok(rows)
}
