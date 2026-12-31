//! Running the extractions of a run, each from the version of the store the one before it
//! left.

use mergus_contracts::{Text, Told};
use std::cell::RefCell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::datatypes::Schema;
use mergus_adapter::{AdapterError, Deferred, VersionRef};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Timestamp};
use mergus_project::{Seed, Source};
use mergus_security::{PiiKey, Witness};
use mergus_source::{AttachedSource, DeclaredTable, SourceCare};

use super::loading::{Attach, Loadable};
use super::planned::{Item, SEED, chosen, file_location, seed_table, tables_read};
use super::recording::{Committed, keep, keep_record};
use super::sheets::lines;
use super::{InputPorts, LoadReport, TableState, seed};
use crate::complete::{self, CompleteRaw, OlderInput, last_complete};
use crate::raw_load::{Outcome, load_raw, record};
use crate::registry::{LOADS, record_load};
use crate::registry_read::loads_of;
use crate::{
    Detected, FileLoad, FilePorts, LoadMode, PartFiles, RawError, RawLoad, Stores, TableLoad,
    TableLoads, Watermarks, load_files, load_table, new_load_id,
};

/// The stores the loads of a run write through, with what the last load left.
pub(crate) struct RunStores<'a> {
    /// The store. The marks of a load that changed something are in the commit of its rows;
    /// those of a load that changed nothing wait for the next commit, and [`Loader::load`]
    /// makes one after a failed one, and [`Loader::end`] one: a crash loses only the marks of
    /// loads that changed nothing, which the next run does again.
    pub(crate) store: Deferred<'a>,
    /// The rows of the loads this run recorded.
    pub(crate) committed: Committed,
    /// The load id of each table read from a source with `raw = false`, by the name its
    /// readers give it.
    pub(crate) direct: Direct,
    /// The key of pseudonyms.
    pub(crate) pii_key: Option<PiiKey>,
    /// The witness of the secret values the process read (MG-REQ-0145).
    pub(crate) witness: Option<&'a Witness>,
    /// Where the loads keep what they read until it is in the store (MG-REQ-0469.1).
    pub(crate) parts: PathBuf,
    /// Why nothing of a source is read, by the name of the source (MG-REQ-0756.3).
    pub(crate) stopped: BTreeMap<String, StepFailure>,
}

/// The load ids of [`RunStores::direct`].
pub(crate) type Direct = Rc<RefCell<BTreeMap<String, String>>>;

/// The store and the attached sources the extractions share.
pub(crate) struct Loader<'a> {
    ports: InputPorts<'a>,
    project: Loadable<'a>,
    /// A table that loaded well since then is not loaded again.
    since: Option<Timestamp>,
    pub(crate) stores: RunStores<'a>,
    /// The version of the store before the first load.
    before: Option<VersionRef>,
    attach: Box<Attach<'a>>,
    attached: BTreeMap<String, AttachedSource>,
    /// Why a source could not be attached, with the tables that were told: one of them that asks
    /// again attaches it again.
    refused: BTreeMap<String, (StepFailure, BTreeSet<String>)>,
    /// The tables whose last load failed: one that is loaded again attaches its source again.
    failed: BTreeSet<String>,
    /// What the PII detector reported, shared with the inputs (MG-REQ-0406).
    pub(crate) detected: Rc<RefCell<Detected>>,
    /// The other report lines of the loads, shared with the inputs.
    pub(crate) report: Rc<RefCell<LoadReport>>,
}

impl<'a> Loader<'a> {
    pub(crate) fn new(
        ports: InputPorts<'a>,
        (project, since): (Loadable<'a>, Option<Timestamp>),
        stores: RunStores<'a>,
        attach: Box<Attach<'a>>,
    ) -> Self {
        Self {
            ports,
            project,
            since,
            before: stores.store.version(),
            stores,
            attach,
            attached: BTreeMap::new(),
            refused: BTreeMap::new(),
            failed: BTreeSet::new(),
            detected: Rc::default(),
            report: Rc::default(),
        }
    }

    /// Extracts `item`; a table load checks `cancel` between its chunks. The registry rows of a
    /// load that changed raw are in the commit of its rows, and those of one that failed are
    /// committed here; those of a load that changed nothing wait for the next commit
    /// (MG-REQ-1355.2).
    pub(crate) fn load(
        &mut self,
        item: &Item<'a>,
        cancel: &CancelToken,
    ) -> Result<(), StepFailure> {
        let name = item.table();
        if let Some(stopped) = self.stores.stopped.get(&item.recorded().0).cloned() {
            self.refuse(item, stopped.code)?;
            return Err(StepFailure { name, ..stopped });
        }
        if self.goes_on(item)? {
            return Ok(());
        }
        if self.failed.remove(&name) {
            self.attached.remove(&item.recorded().0);
        }
        let failure = |code: Option<&'static str>, message: Text| StepFailure {
            rule: None,
            name: name.clone(),
            code,
            message,
        };
        let raw = |error: RawError| failure(error.code(), error.text());
        let loaded = match item {
            Item::Table { source, table, .. } if file_location(source).is_some() => {
                self.load_file_table(source, table, cancel, &failure)
            }
            Item::Table {
                source,
                table,
                raw: true,
            } => self.load_table(source, table, cancel, &failure),
            Item::Table { source, table, .. } => self.record_raw_off(source, table).map_err(raw),
            Item::Seed(found) => self.load_seed(found, &failure),
        };
        // The failure of the load is the error reported; its rows are a best effort.
        let flushed = if loaded.is_err() {
            self.failed.insert(name.clone());
            self.flush()
        } else {
            self.keep();
            Ok(())
        };
        let flushed = flushed.map_err(RawError::Registry).map_err(raw);
        loaded.and(flushed)
    }

    /// Whether an earlier run, which this one goes on with, already loaded `item`.
    fn goes_on(&self, item: &Item<'a>) -> Result<bool, StepFailure> {
        let Some(since) = self.since.filter(|_| !item.is_raw_off()) else {
            return Ok(false);
        };
        let state = self.state(item).map_err(|error| told(item, &error))?;
        let loaded = state.loaded_at.is_some_and(|at| at >= since);
        Ok(loaded && state.failing_since.is_none())
    }

    /// How the loads of `item` go now.
    pub(crate) fn state(&self, item: &Item<'_>) -> Result<TableState, RawError> {
        let Some(version) = self.stores.store.version() else {
            return Ok(TableState::default());
        };
        let loads = loads_of(
            &self.stores.store,
            &version,
            &item.recorded().0,
            &item.declared(),
        )?;
        Ok(TableState::of(&loads))
    }

    /// How the loads of each of `tables`, by the name the models read it, go now.
    pub(crate) fn states(
        &self,
        tables: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, TableState>, RawError> {
        chosen(self.project.configuration, self.project.seeds, Some(tables))
            .iter()
            .map(|item| Ok((item.table(), self.state(item)?)))
            .collect()
    }

    /// The last complete raw that a run recorded.
    pub(crate) fn last_complete(&self) -> Result<Option<CompleteRaw>, RawError> {
        match self.stores.store.version() {
            Some(version) => last_complete(&self.stores.store, &version),
            None => Ok(None),
        }
    }

    /// Commits the marks of the loads that changed nothing, with a complete raw when `complete`
    /// holds one: the names the models read, and the tables that a person goes on without
    /// (MG-REQ-0757.3). None is recorded when the last one is still what raw holds and no load was
    /// made. Returns the version that holds raw as the loads left it.
    pub(crate) fn end(
        &mut self,
        complete: Option<(&BTreeSet<String>, &BTreeSet<String>)>,
    ) -> Result<Option<VersionRef>, RawError> {
        let version = self.stores.store.version();
        if let (Some(found), Some(version)) = (complete, &version) {
            let last = last_complete(&self.stores.store, version)?;
            let older = self.older(version, found)?;
            let same = last.is_some_and(|last| last.older == older);
            if !same || self.stores.store.waits() || self.before.as_ref() != Some(version) {
                let complete = CompleteRaw {
                    version: version.clone(),
                    at: self.ports.clock.now(),
                    older,
                };
                let recorded = complete::record(&mut self.stores.store, &complete);
                recorded.map_err(RawError::Registry)?;
            }
        }
        self.flush().map_err(RawError::Registry)?;
        Ok(version.or_else(|| self.stores.store.version()))
    }

    /// The tables of `read`, by the names the models read them, whose rows at `version` are of an
    /// earlier load: those whose last load failed, and those of `without`, sorted
    /// (MG-REQ-0755.3).
    fn older(
        &self,
        version: &VersionRef,
        (read, without): (&BTreeSet<String>, &BTreeSet<String>),
    ) -> Result<Vec<OlderInput>, RawError> {
        let without = tables_read(self.project.configuration, self.project.seeds, without);
        let mut older = Vec::new();
        for item in chosen(self.project.configuration, self.project.seeds, Some(read)) {
            let store = &self.stores.store;
            let loads = loads_of(store, version, &item.recorded().0, &item.declared())?;
            let table = item.table();
            let late = loads.failing_since.is_some() || without.contains(&table);
            if let (true, Some(loaded_at)) = (late, loads.loaded_at()) {
                older.push(OlderInput { table, loaded_at });
            }
        }
        older.sort();
        Ok(older)
    }

    /// Commits the registry rows of the loads that changed nothing.
    pub(crate) fn flush(&mut self) -> Result<(), AdapterError> {
        let flushed = self.stores.store.flush();
        self.keep();
        flushed
    }

    /// Reports the rows of `mergus.loads` committed since the last call (MG-REQ-1102.2).
    fn keep(&mut self) {
        let mut rows = self.stores.store.take_committed();
        rows.retain(|(table, _)| table == LOADS);
        let rows: Vec<RecordBatch> = rows.into_iter().map(|(_, rows)| rows).collect();
        keep(&self.stores.committed, &rows);
    }

    /// Loads `table` of `source` into raw by chunks (MG-REQ-0412).
    fn load_table(
        &mut self,
        source: &'a Source,
        table: &DeclaredTable,
        cancel: &CancelToken,
        failure: &dyn Fn(Option<&'static str>, Text) -> StepFailure,
    ) -> Result<(), StepFailure> {
        let care = SourceCare::of(source, self.ports.environment);
        let load = TableLoad {
            source,
            table,
            chunk_rows: Some(care.budget().chunk_rows),
            version: self.stores.store.version(),
            pii_key: self.stores.pii_key.as_ref(),
        };
        let attached = attached(
            (&mut self.attached, &mut self.refused),
            (source, &care),
            (&table.raw().current.to_lowercase(), &mut self.attach),
        );
        let attached = match attached {
            Ok(attached) => attached,
            Err(refused) => {
                let item = Item::Table {
                    source,
                    table: table.clone(),
                    raw: true,
                };
                self.refuse(&item, refused.code)?;
                return Err(refused);
            }
        };
        let mut stores = Stores {
            store: &mut self.stores.store,
            clock: self.ports.clock,
            random: self.ports.random,
            cancel: Some(cancel),
            witness: self.stores.witness,
            parts: PartFiles {
                files: self.ports.files,
                folder: &self.stores.parts,
            },
        };
        let outcome = load_table(&mut stores, attached, &load)
            .map_err(|error| failure(error.code(), error.text()))?;
        let mut detected = self.detected.borrow_mut();
        detected.held.extend(outcome.held);
        detected.passed.extend(outcome.passed);
        let mut report = self.report.borrow_mut();
        report
            .lines
            .extend(outcome.renumbered.iter().map(Told::text));
        report.late.extend(outcome.late);
        Ok(())
    }

    /// Loads `table` of the `files` source `source` into raw, file by file (MG-REQ-0452,
    /// MG-REQ-0453).
    fn load_file_table(
        &mut self,
        source: &'a Source,
        table: &DeclaredTable,
        cancel: &CancelToken,
        failure: &dyn Fn(Option<&'static str>, Text) -> StepFailure,
    ) -> Result<(), StepFailure> {
        let location = file_location(source).unwrap_or_default();
        let directory = self.project.root.join(location);
        let load = FileLoad {
            source,
            table,
            location,
            directory: &directory,
            projection: None,
            version: self.stores.store.version(),
            pii_key: self.stores.pii_key.as_ref(),
        };
        let mut stores = Stores {
            store: &mut self.stores.store,
            clock: self.ports.clock,
            random: self.ports.random,
            cancel: Some(cancel),
            witness: self.stores.witness,
            parts: PartFiles {
                files: self.ports.files,
                folder: &self.stores.parts,
            },
        };
        let ports = FilePorts {
            fs: self.ports.files,
            database: self.ports.database,
        };
        let outcome = load_files(&mut stores, ports, &load)
            .map_err(|error| failure(error.code(), error.text()))?;
        let project = (self.project.root, &self.project.configuration.sources[..]);
        let lines = lines(project, (source, table), &outcome);
        self.report.borrow_mut().lines.extend(lines);
        let mut detected = self.detected.borrow_mut();
        detected.held.extend(outcome.held);
        detected.passed.extend(outcome.passed);
        Ok(())
    }

    /// Records the extraction of `table` of `source`, which has `raw = false`: nothing is
    /// written to the store, and operations gets its row, with `mode = 'raw_off'`
    /// (MG-REQ-0517.1).
    fn record_raw_off(&mut self, source: &Source, table: &DeclaredTable) -> Result<(), RawError> {
        let load = RawLoad {
            source: source.name.clone(),
            table: table.clone(),
            load_id: new_load_id(self.ports.clock, self.ports.random),
            extracted_at: self.ports.clock.now(),
            schema: Arc::new(Schema::empty()),
            rows: Vec::new(),
            deleted: Vec::new(),
        };
        let watermarks = Watermarks::default();
        let row = record(
            self.ports.clock,
            &load,
            LoadMode::RawOff,
            &watermarks,
            Outcome::Ok,
        );
        keep_record(&self.stores.committed, &row).map_err(|error| RawError::Rows {
            table: table.name.clone(),
            error,
        })?;
        let name = table.raw().current.to_lowercase();
        self.stores.direct.borrow_mut().insert(name, load.load_id);
        Ok(())
    }

    /// The load of `table` of `source` that begins now, still without rows.
    fn begun(&self, source: &str, table: DeclaredTable) -> RawLoad {
        RawLoad {
            source: source.to_owned(),
            table,
            load_id: new_load_id(self.ports.clock, self.ports.random),
            extracted_at: self.ports.clock.now(),
            schema: Arc::new(Schema::empty()),
            rows: Vec::new(),
            deleted: Vec::new(),
        }
    }

    /// Loads `seed` as `raw.seed__<name>`, unless its hash is the `watermark_after` of its
    /// last load (MG-REQ-0645).
    fn load_seed(
        &mut self,
        found: &Seed,
        failure: &dyn Fn(Option<&'static str>, Text) -> StepFailure,
    ) -> Result<(), StepFailure> {
        let raw = |error: RawError| failure(error.code(), error.text());
        let table = seed_table(found);
        let previous = self.stores.store.version();
        let loads = previous
            .as_ref()
            .map_or(Ok(TableLoads::default()), |version| {
                loads_of(&self.stores.store, version, SEED, &table)
            });
        let last = loads.map_err(raw)?.last;
        let failed = last.as_ref().is_some_and(|last| !last.ok);
        let before = last.and_then(|last| last.watermark_after);
        if before.as_deref() == Some(found.hash.as_str()) && !failed {
            return Ok(());
        }
        let bytes = self
            .ports
            .files
            .read(&self.project.root.join(&found.path))
            .map_err(|error| failure(error.code(), error.text()))?;
        let mut load = self.begun(SEED, table);
        let watermarks = Watermarks {
            before,
            after: Some(found.hash.clone()),
            deletes_checked_at: None,
        };
        let rows = match seed::typed(self.ports.database, found, &bytes) {
            Ok(rows) => rows,
            Err(error) => {
                self.record_failed(&load, &watermarks).map_err(raw)?;
                return Err(failure(Some(seed::SEED_FAILED), error.message(found)));
            }
        };
        load.schema = rows.schema();
        load.rows = vec![rows];
        load_raw(
            (&mut self.stores.store, self.stores.witness),
            self.ports.clock,
            &load,
            previous.as_ref(),
            &watermarks,
        )
        .map(drop)
        .map_err(raw)
    }

    /// Records the load of `item`, whose source could not be read because of `code`, in
    /// `mergus.loads`.
    fn refuse(&mut self, item: &Item<'_>, code: Option<&'static str>) -> Result<(), StepFailure> {
        if item.is_raw_off() {
            return Ok(());
        }
        let (source, _) = item.recorded();
        let recorded = self.record_refused(&source, &item.declared(), code);
        recorded.map_err(|error| told(item, &error))
    }

    /// [`Loader::refuse`] of `table` of `source`.
    fn record_refused(
        &mut self,
        source: &str,
        table: &DeclaredTable,
        code: Option<&'static str>,
    ) -> Result<(), RawError> {
        let load = self.begun(source, table.clone());
        let loads = match self.stores.store.version() {
            Some(version) => loads_of(&self.stores.store, &version, source, table)?,
            None => TableLoads::default(),
        };
        let before = loads.last.and_then(|last| last.watermark_after);
        let mode = match before.is_some() && table.incremental.is_some() {
            true => LoadMode::Incremental,
            false => LoadMode::Full,
        };
        let watermarks = Watermarks {
            before,
            ..Watermarks::default()
        };
        let row = record(
            self.ports.clock,
            &load,
            mode,
            &watermarks,
            Outcome::Failed(code),
        );
        record_load(&mut self.stores.store, self.stores.witness, &row)
            .map_err(RawError::Registry)?;
        self.flush().map_err(RawError::Registry)
    }

    /// Records the seed load `load`, which failed, in `mergus.loads` with the code of a seed that
    /// cannot be loaded, 0 rows and its `watermark_before` (MG-REQ-0645.4, MG-REQ-0514.1).
    fn record_failed(&mut self, load: &RawLoad, watermarks: &Watermarks) -> Result<(), RawError> {
        let outcome = Outcome::Failed(Some(seed::SEED_FAILED));
        let row = record(self.ports.clock, load, LoadMode::Full, watermarks, outcome);
        record_load(&mut self.stores.store, self.stores.witness, &row)
            .map(drop)
            .map_err(RawError::Registry)
    }
}

/// The failure `error` of the load of `item`.
fn told(item: &Item<'_>, error: &RawError) -> StepFailure {
    StepFailure {
        rule: None,
        name: item.table(),
        code: error.code(),
        message: error.text(),
    }
}

/// `source`, attached with `care` by `attach` unless it already is among `attached`, for `table`;
/// or why it cannot be, which each table is told once before it is tried again.
fn attached<'l, 'a>(
    (attached, refused): (
        &'l mut BTreeMap<String, AttachedSource>,
        &mut BTreeMap<String, (StepFailure, BTreeSet<String>)>,
    ),
    (source, care): (&Source, &SourceCare),
    (table, attach): (&str, &mut Box<Attach<'a>>),
) -> Result<&'l mut AttachedSource, StepFailure> {
    if let Some((failure, told)) = refused.get_mut(&source.name)
        && told.insert(table.to_owned())
    {
        return Err(StepFailure {
            name: table.to_owned(),
            ..failure.clone()
        });
    }
    refused.remove(&source.name);
    match attached.entry(source.name.clone()) {
        Entry::Occupied(entry) => Ok(entry.into_mut()),
        Entry::Vacant(entry) => match attach(source, care) {
            Ok(found) => Ok(entry.insert(found)),
            Err(failure) => {
                let failure = StepFailure {
                    name: table.to_owned(),
                    ..failure
                };
                let told = BTreeSet::from([table.to_owned()]);
                refused.insert(source.name.clone(), (failure.clone(), told));
                Err(failure)
            }
        },
    }
}
