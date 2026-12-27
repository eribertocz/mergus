//! Running the extractions of a run, each from the versions of raw and ops the one before it
//! left.

use mergus_contracts::{Text, Told, text};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::datatypes::Schema;
use mergus_adapter::{AdapterError, Deferred, StorageAdapter, VersionRef};
use mergus_plan::StepFailure;
use mergus_ports::CancelToken;
use mergus_project::{ReadProject, Seed, Source};
use mergus_security::{PiiKey, Witness};
use mergus_source::{AttachedSource, DeclaredTable, SourceCare};

use super::planned::{Item, SEED, file_location, seed_table};
use super::recording::{Committed, keep};
use super::sheets::lines;
use super::{InputPorts, LoadReport, seed};
use crate::raw_load::{Outcome, load_raw_recorded, raw_off, record};
use crate::registry::{LOADS, checked_record_load};
use crate::{
    Detected, FileLoad, FilePorts, LoadMode, RawError, RawLoad, Stores, TableLoad, TableLoads,
    Watermarks, load_files, load_table, new_load_id, table_loads,
};

/// The stores the loads of a run write through, with what the last load left.
pub(crate) struct RunStores<'a> {
    /// The storage adapter of raw.
    pub(crate) raw: Box<dyn StorageAdapter + 'a>,
    /// The ops store, which holds the registries. [`Loader::load`] flushes it after a load that
    /// changed raw, ended an interrupted load or failed, and after the last one: a crash loses
    /// only the rows of loads that changed nothing, which the next run does again.
    pub(crate) ops: Deferred<'a>,
    /// The `ops.loads` rows this run committed.
    pub(crate) committed: Committed,
    /// The latest version of raw; `None` before its first commit.
    pub(crate) raw_version: Option<VersionRef>,
    /// The key of pseudonyms.
    pub(crate) pii_key: Option<PiiKey>,
    /// The witness of the secret values the process read (MG-REQ-0145).
    pub(crate) witness: Option<&'a Witness>,
    /// Whether the last load ended an interrupted one.
    pub(crate) resumed: bool,
}

/// The stores, the attached sources and the versions the extractions share.
pub(crate) struct Loader<'a> {
    ports: InputPorts<'a>,
    root: &'a Path,
    /// Every source of the project.
    sources: &'a [Source],
    stores: RunStores<'a>,
    attached: BTreeMap<String, AttachedSource>,
    /// What the PII detector reported, shared with the inputs (MG-REQ-0406).
    pub(crate) detected: Rc<RefCell<Detected>>,
    /// The other report lines of the loads, shared with the inputs.
    pub(crate) report: Rc<RefCell<LoadReport>>,
}

impl<'a> Loader<'a> {
    pub(crate) fn new(
        ports: InputPorts<'a>,
        project: &'a ReadProject,
        stores: RunStores<'a>,
        attached: BTreeMap<String, AttachedSource>,
    ) -> Self {
        Self {
            ports,
            root: &project.root,
            sources: &project.configuration.sources,
            stores,
            attached,
            detected: Rc::default(),
            report: Rc::default(),
        }
    }

    /// Extracts `item`; a table load checks `cancel` between its chunks. The registry rows of
    /// a load that changed raw, ended an interrupted load or failed are committed with it;
    /// those of a load that changed nothing wait for the next commit, and `last` makes one
    /// (MG-REQ-1355.2).
    pub(crate) fn load(
        &mut self,
        item: &Item<'a>,
        cancel: &CancelToken,
        last: bool,
    ) -> Result<(), StepFailure> {
        let name = item.table();
        let failure = |code: Option<&'static str>, message: Text| StepFailure {
            name: name.clone(),
            code,
            message,
        };
        let raw = |error: RawError| failure(error.code(), error.text());
        let before = self.stores.raw_version.clone();
        self.stores.resumed = false;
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
        let changed = self.stores.resumed || self.stores.raw_version != before;
        // The failure of the load is the error reported; its rows are a best effort.
        let flushed = if last || changed || loaded.is_err() {
            self.flush()
        } else {
            self.keep();
            Ok(())
        };
        let flushed = flushed.map_err(RawError::Registry).map_err(raw);
        loaded.and(flushed)
    }

    /// Commits the registry rows of the loads that changed nothing.
    pub(crate) fn flush(&mut self) -> Result<(), AdapterError> {
        let flushed = self.stores.ops.flush();
        self.keep();
        flushed
    }

    /// Reports the rows of `ops.loads` committed since the last call (MG-REQ-1102.2).
    fn keep(&mut self) {
        let mut rows = self.stores.ops.take_committed();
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
            raw_version: self.stores.raw_version.clone(),
            ops_version: self.stores.ops.version(),
            pii_key: self.stores.pii_key.as_ref(),
        };
        let Some(attached) = self.attached.get_mut(&source.name) else {
            let message = text!("load-source-not-attached", source_name = &source.name);
            return Err(failure(None, message));
        };
        let mut stores = Stores {
            raw: self.stores.raw.as_mut(),
            ops: &mut self.stores.ops,
            clock: self.ports.clock,
            random: self.ports.random,
            cancel: Some(cancel),
            witness: self.stores.witness,
        };
        let outcome = load_table(&mut stores, attached, &load)
            .map_err(|error| failure(error.code(), Text::verbatim(error.to_string())))?;
        let mut detected = self.detected.borrow_mut();
        detected.held.extend(outcome.held);
        detected.passed.extend(outcome.passed);
        let mut report = self.report.borrow_mut();
        report
            .lines
            .extend(outcome.renumbered.iter().map(Told::text));
        report.late.extend(outcome.late);
        self.stores.raw_version = outcome.raw_version;
        self.stores.resumed = outcome.resumed;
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
        let directory = self.root.join(location);
        let load = FileLoad {
            source,
            table,
            location,
            directory: &directory,
            projection: None,
            raw_version: self.stores.raw_version.clone(),
            ops_version: self.stores.ops.version(),
            pii_key: self.stores.pii_key.as_ref(),
        };
        let mut stores = Stores {
            raw: self.stores.raw.as_mut(),
            ops: &mut self.stores.ops,
            clock: self.ports.clock,
            random: self.ports.random,
            cancel: Some(cancel),
            witness: self.stores.witness,
        };
        let ports = FilePorts {
            fs: self.ports.files,
            database: self.ports.database,
        };
        let outcome = load_files(&mut stores, ports, &load)
            .map_err(|error| failure(error.code(), Text::verbatim(error.to_string())))?;
        let project = (self.root, self.sources);
        let lines = lines(project, (source, table), &outcome);
        self.report.borrow_mut().lines.extend(lines);
        let mut detected = self.detected.borrow_mut();
        detected.held.extend(outcome.held);
        detected.passed.extend(outcome.passed);
        self.stores.raw_version = outcome.raw_version;
        self.stores.resumed = outcome.resumed;
        Ok(())
    }

    /// Records the extraction of `table` of `source`, which has `raw = false`: a row of
    /// `ops.loads` with `mode = 'raw_off'`, nothing written to raw (MG-REQ-0517.1).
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
        raw_off(
            (&mut self.stores.ops, self.stores.witness),
            self.ports.clock,
            &load,
            &Watermarks::default(),
        )
        .map(drop)
    }

    /// Loads `seed` as `raw.seed__<name>`, unless its hash is the `watermark_after` of its
    /// last load (MG-REQ-0645).
    fn load_seed(
        &mut self,
        found: &Seed,
        failure: &dyn Fn(Option<&'static str>, Text) -> StepFailure,
    ) -> Result<(), StepFailure> {
        let raw = |error: RawError| failure(error.code(), Text::verbatim(error.to_string()));
        let table = seed_table(found);
        let before = self
            .recorded(&table.name)
            .map_err(raw)?
            .last
            .and_then(|last| last.watermark_after);
        if before.as_deref() == Some(found.hash.as_str()) {
            return Ok(());
        }
        let bytes = self
            .ports
            .files
            .read(&self.root.join(&found.path))
            .map_err(|error| failure(error.code(), Text::verbatim(error.to_string())))?;
        let mut load = RawLoad {
            source: SEED.to_owned(),
            table,
            load_id: new_load_id(self.ports.clock, self.ports.random),
            extracted_at: self.ports.clock.now(),
            schema: Arc::new(Schema::empty()),
            rows: Vec::new(),
            deleted: Vec::new(),
        };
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
        self.write_seed(&load, &watermarks).map_err(raw)
    }

    /// Writes the seed load `load` into raw and records it, chaining both versions.
    fn write_seed(&mut self, load: &RawLoad, watermarks: &Watermarks) -> Result<(), RawError> {
        let (written, _) = load_raw_recorded(
            self.stores.raw.as_mut(),
            (&mut self.stores.ops, self.stores.witness),
            self.ports.clock,
            load,
            self.stores.raw_version.as_ref(),
            watermarks,
        )?;
        self.stores.raw_version = Some(written);
        Ok(())
    }

    /// Records the seed load `load`, which failed, in `ops.loads` with the code of a seed that
    /// cannot be loaded, 0 rows and its `watermark_before` (MG-REQ-0645.4, MG-REQ-0514.1).
    fn record_failed(&mut self, load: &RawLoad, watermarks: &Watermarks) -> Result<(), RawError> {
        let outcome = Outcome::Failed(Some(seed::SEED_FAILED));
        let row = record(self.ports.clock, load, LoadMode::Full, watermarks, outcome);
        checked_record_load(&mut self.stores.ops, self.stores.witness, &row)
            .map(drop)
            .map_err(RawError::Registry)
    }

    /// The loads of the seed table `table` recorded in `ops.loads`; none before its first.
    fn recorded(&self, table: &str) -> Result<TableLoads, RawError> {
        let Some(version) = self.stores.ops.version() else {
            return Ok(TableLoads::default());
        };
        match table_loads(&self.stores.ops, &version, SEED, table) {
            Err(RawError::Registry(AdapterError::VersionUnavailable { .. })) => {
                Ok(TableLoads::default())
            }
            other => other,
        }
    }
}
