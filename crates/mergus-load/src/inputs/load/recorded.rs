//! The loads that read no table of a source: a seed, one whose source could not be read, and one with
//! `raw = false`, which only leaves its row.

use std::sync::Arc;

use arrow::datatypes::Schema;
use mergus_contracts::{Text, Told};
use mergus_plan::StepFailure;
use mergus_project::{Seed, Source};
use mergus_source::DeclaredTable;

use super::{Loader, told};
use crate::inputs::planned::{Item, SEED, seed_table};
use crate::inputs::recording::keep_record;
use crate::inputs::seed;
use crate::raw_load::{Outcome, load_raw, record};
use crate::registry::record_load;
use crate::registry_read::loads_of;
use crate::{LoadMode, RawError, RawLoad, TableLoads, Watermarks, new_load_id};

impl Loader<'_> {
    /// Records the extraction of `table` of `source`, which has `raw = false`: nothing is
    /// written to the store, and operations gets its row, with `mode = 'raw_off'`
    /// (MG-REQ-0517.1).
    pub(super) fn record_raw_off(
        &mut self,
        source: &Source,
        table: &DeclaredTable,
    ) -> Result<(), RawError> {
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
    pub(super) fn load_seed(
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
    pub(super) fn refuse(
        &mut self,
        item: &Item<'_>,
        code: Option<&'static str>,
    ) -> Result<(), StepFailure> {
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
