//! Running the extractions of a run, each from the versions of raw and ops the one before it
//! left.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use arrow::datatypes::Schema;
use mergus_adapter::AdapterError;
use mergus_plan::StepFailure;
use mergus_ports::CancelToken;
use mergus_project::{Seed, Source};
use mergus_source::{AttachedSource, DeclaredTable, SourceCare};

use super::planned::{Item, SEED, file_location, seed_table};
use super::{InputPorts, InputStores, LoadReport, seed};
use crate::raw_load::{Outcome, load_raw_recorded, raw_off, record};
use crate::registry::checked_record_load;
use crate::{
    Detected, FileLoad, FilePorts, LoadMode, RawError, RawLoad, Stores, TableLoad, TableLoads,
    Watermarks, load_files, load_table, new_load_id, table_loads,
};

/// The stores, the attached sources and the versions the extractions share.
pub(crate) struct Loader<'a> {
    ports: InputPorts<'a>,
    root: &'a Path,
    stores: InputStores<'a>,
    attached: BTreeMap<String, AttachedSource>,
    /// What the PII detector reported, shared with the inputs (MG-REQ-0406).
    pub(crate) detected: Rc<RefCell<Detected>>,
    /// The other report lines of the loads, shared with the inputs.
    pub(crate) report: Rc<RefCell<LoadReport>>,
    /// The registry rows the run committed, read back at each new version (MG-REQ-1102.2).
    recorded: super::recording::Recorded,
    /// Their `ops.loads` rows, shared with the inputs.
    pub(crate) committed: super::recording::Committed,
}

impl<'a> Loader<'a> {
    pub(crate) fn new(
        ports: InputPorts<'a>,
        root: &'a Path,
        stores: InputStores<'a>,
        attached: BTreeMap<String, AttachedSource>,
    ) -> Self {
        let recorded =
            super::recording::Recorded::before(&*stores.ops, stores.ops_version.as_ref());
        let committed = std::sync::Arc::clone(&recorded.committed);
        Self {
            ports,
            root,
            stores,
            attached,
            detected: Rc::default(),
            report: Rc::default(),
            recorded,
            committed,
        }
    }

    /// Extracts `item`; a table load checks `cancel` between its chunks.
    pub(crate) fn load(
        &mut self,
        item: &Item<'a>,
        cancel: &CancelToken,
    ) -> Result<(), StepFailure> {
        let name = item.table();
        let failure = |code: Option<&'static str>, message: String| StepFailure {
            name: name.clone(),
            code,
            message,
        };
        let raw = |error: RawError| failure(error.code(), error.to_string());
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
        // MG-REQ-1102.2: the registry rows this load committed, failed loads included.
        let ops = &*self.stores.ops;
        self.recorded.note(ops, self.stores.ops_version.as_ref());
        loaded
    }

    /// Loads `table` of `source` into raw by chunks (MG-REQ-0412).
    fn load_table(
        &mut self,
        source: &'a Source,
        table: &DeclaredTable,
        cancel: &CancelToken,
        failure: &dyn Fn(Option<&'static str>, String) -> StepFailure,
    ) -> Result<(), StepFailure> {
        let care = SourceCare::of(source, self.ports.environment);
        let load = TableLoad {
            source,
            table,
            chunk_rows: Some(care.budget().chunk_rows),
            raw_version: self.stores.raw_version.clone(),
            ops_version: self.stores.ops_version.clone(),
            pii_key: self.stores.pii_key.as_ref(),
        };
        let Some(attached) = self.attached.get_mut(&source.name) else {
            let message = format!("internal error: source `{}` is not attached", source.name);
            return Err(failure(None, message));
        };
        let mut stores = Stores {
            raw: self.stores.raw.as_mut(),
            ops: self.stores.ops.as_mut(),
            clock: self.ports.clock,
            random: self.ports.random,
            cancel: Some(cancel),
            witness: self.stores.witness,
        };
        let outcome = load_table(&mut stores, attached, &load)
            .map_err(|error| failure(error.code(), error.to_string()))?;
        let mut detected = self.detected.borrow_mut();
        detected.held.extend(outcome.held);
        detected.passed.extend(outcome.passed);
        let mut report = self.report.borrow_mut();
        report
            .lines
            .extend(outcome.renumbered.iter().map(ToString::to_string));
        report.late.extend(outcome.late);
        self.stores.raw_version = outcome.raw_version;
        self.stores.ops_version = Some(outcome.ops_version);
        Ok(())
    }

    /// Loads `table` of the `files` source `source` into raw, file by file (MG-REQ-0452,
    /// MG-REQ-0453).
    fn load_file_table(
        &mut self,
        source: &'a Source,
        table: &DeclaredTable,
        cancel: &CancelToken,
        failure: &dyn Fn(Option<&'static str>, String) -> StepFailure,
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
            ops_version: self.stores.ops_version.clone(),
            pii_key: self.stores.pii_key.as_ref(),
        };
        let mut stores = Stores {
            raw: self.stores.raw.as_mut(),
            ops: self.stores.ops.as_mut(),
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
            .map_err(|error| failure(error.code(), error.to_string()))?;
        let mut detected = self.detected.borrow_mut();
        detected.held.extend(outcome.held);
        detected.passed.extend(outcome.passed);
        let mut report = self.report.borrow_mut();
        report.lines.extend(outcome.no_match);
        report
            .lines
            .extend(outcome.renumbered.iter().map(ToString::to_string));
        self.stores.raw_version = outcome.raw_version;
        self.stores.ops_version = Some(outcome.ops_version);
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
        let recorded = raw_off(
            (self.stores.ops.as_mut(), self.stores.witness),
            self.ports.clock,
            &load,
            &Watermarks::default(),
        )?;
        self.stores.ops_version = Some(recorded);
        Ok(())
    }

    /// Loads `seed` as `raw.seed__<name>`, unless its hash is the `watermark_after` of its
    /// last load (MG-REQ-0645).
    fn load_seed(
        &mut self,
        found: &Seed,
        failure: &dyn Fn(Option<&'static str>, String) -> StepFailure,
    ) -> Result<(), StepFailure> {
        let raw = |error: RawError| failure(error.code(), error.to_string());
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
            .map_err(|error| failure(error.code(), error.to_string()))?;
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
        let (written, recorded) = load_raw_recorded(
            self.stores.raw.as_mut(),
            (self.stores.ops.as_mut(), self.stores.witness),
            self.ports.clock,
            load,
            self.stores.raw_version.as_ref(),
            watermarks,
        )?;
        self.stores.raw_version = Some(written);
        self.stores.ops_version = Some(recorded);
        Ok(())
    }

    /// Records the seed load `load`, which failed, in `ops.loads` with the code of a seed that
    /// cannot be loaded, 0 rows and its `watermark_before` (MG-REQ-0645.4, MG-REQ-0514.1).
    fn record_failed(&mut self, load: &RawLoad, watermarks: &Watermarks) -> Result<(), RawError> {
        let outcome = Outcome::Failed(Some(seed::SEED_FAILED));
        let row = record(self.ports.clock, load, LoadMode::Full, watermarks, outcome);
        let ops = self.stores.ops.as_mut();
        let recorded =
            checked_record_load(ops, self.stores.witness, &row).map_err(RawError::Registry)?;
        self.stores.ops_version = Some(recorded);
        Ok(())
    }

    /// The loads of the seed table `table` recorded in `ops.loads`; none before its first.
    fn recorded(&self, table: &str) -> Result<TableLoads, RawError> {
        let Some(version) = &self.stores.ops_version else {
            return Ok(TableLoads::default());
        };
        match table_loads(self.stores.ops.as_ref(), version, SEED, table) {
            Err(RawError::Registry(AdapterError::VersionUnavailable { .. })) => {
                Ok(TableLoads::default())
            }
            other => other,
        }
    }
}
