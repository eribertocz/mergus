//! Running the extractions of a run, each from the version of the store the one before it
//! left.

mod attached;
mod recorded;

use mergus_contracts::{Text, Told};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use arrow::array::RecordBatch;
use mergus_adapter::{AdapterError, Deferred, StorageAdapter, VersionRef};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Timestamp};
use mergus_project::Source;
use mergus_security::{PiiKey, Witness};
use mergus_source::{AttachedSource, DeclaredTable, SourceCare};

use attached::attached;

use super::loading::{Attach, Loadable};
use super::planned::{Item, chosen, file_location, tables_read};
use super::recording::{Committed, keep};
use super::sheets::lines;
use super::{InputPorts, LoadReport, TableState};
use crate::complete::{self, CompleteRaw, OlderInput, last_complete};
use crate::registry::LOADS;
use crate::registry_read::loads_of;
use crate::{
    Detected, FileLoad, FilePorts, PartFiles, RawError, Stores, TableLoad, load_files, load_table,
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
            // The next load attaches it again: until then its owner can write it, and fix it.
            self.attached.remove(&item.recorded().0);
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

    /// Releases the sources, which the next load attaches again.
    pub(crate) fn rest(&mut self) {
        self.attached.clear();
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
    /// made after it, by this run or by one that was stopped before it recorded its own. Returns
    /// the version that holds raw as the loads left it.
    pub(crate) fn end(
        &mut self,
        complete: Option<(&BTreeSet<String>, &BTreeSet<String>)>,
    ) -> Result<Option<VersionRef>, RawError> {
        let version = self.stores.store.version();
        if let (Some(found), Some(version)) = (complete, &version) {
            let last = last_complete(&self.stores.store, version)?;
            let (older, loaded_at) = self.older(version, found)?;
            let same = last.is_some_and(|last| last.older == older && loaded_at <= Some(last.at));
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
    /// (MG-REQ-0755.3); and when the last load of any of `read` ended well.
    fn older(
        &self,
        version: &VersionRef,
        (read, without): (&BTreeSet<String>, &BTreeSet<String>),
    ) -> Result<(Vec<OlderInput>, Option<Timestamp>), RawError> {
        let without = tables_read(self.project.configuration, self.project.seeds, without);
        let (mut older, mut last) = (Vec::new(), None);
        for item in chosen(self.project.configuration, self.project.seeds, Some(read)) {
            let store = &self.stores.store;
            let loads = loads_of(store, version, &item.recorded().0, &item.declared())?;
            let table = item.table();
            last = last.max(loads.loaded_at());
            let late = loads.failing_since.is_some() || without.contains(&table);
            if let (true, Some(loaded_at)) = (late, loads.loaded_at()) {
                older.push(OlderInput { table, loaded_at });
            }
        }
        older.sort();
        Ok((older, last))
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
        let beside = (self.stores.witness, self.stores.parts.as_path());
        let mut stores = stores_of(&self.ports, &mut self.stores.store, beside, cancel);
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
        let beside = (self.stores.witness, self.stores.parts.as_path());
        let mut stores = stores_of(&self.ports, &mut self.stores.store, beside, cancel);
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
}

/// What a load of the run writes through, with its parts in `folder`.
fn stores_of<'s>(
    ports: &InputPorts<'s>,
    store: &'s mut dyn StorageAdapter,
    (witness, folder): (Option<&'s Witness>, &'s Path),
    cancel: &'s CancelToken,
) -> Stores<'s> {
    Stores {
        store,
        clock: ports.clock,
        random: ports.random,
        cancel: Some(cancel),
        witness,
        parts: PartFiles {
            files: ports.files,
            folder,
        },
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
