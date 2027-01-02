//! The loads of a run, before any model is planned (MG-REQ-0704, MG-REQ-0753): one
//! [`Extraction`] for each table and seed, so that one that fails changes nothing of the others.
//!
//! - each copied table of a source that keeps raw, loaded with [`crate::load_table`];
//! - each table of a `files` source, loaded with [`crate::load_files`];
//! - each table of a source with `raw = false`, recorded `raw_off` in operations;
//!   nothing is written to the store (MG-REQ-0517.1);
//! - each seed, cast to its declared types and loaded as `raw.seed__<name>`, source `seed`,
//!   with its hash as `watermark_after`; a seed whose hash is the one of its last load is not
//!   loaded again (MG-REQ-0645).
//!
//! Every load chains the version of the store from the one before it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::PoisonError;

use mergus_adapter::{Deferred, StorageAdapter, VersionRef};
use mergus_contracts::text;
use mergus_plan::StepFailure;
use mergus_ports::Timestamp;
use mergus_project::{Configuration, Seed, Source};
use mergus_security::{PiiKey, Witness};
use mergus_source::{AttachedSource, SourceCare, declared_tables};
use serde_json::{Map, Value};

use super::load::{Direct, Loader, RunStores};
use super::planned::{Item, chosen};
use super::registries::registries;
use super::{InputError, InputPorts, LoadReport, TableState, recording};
use crate::complete::CompleteRaw;
use crate::{Detected, Extraction, LOADS_FOLDER, RawError, prune_parts};

/// What the loads read of a project: neither its models nor whether they are valid
/// (MG-REQ-0756).
#[derive(Clone, Copy)]
pub struct Loadable<'a> {
    /// The root of the project.
    pub root: &'a Path,
    /// Its configuration, with its connections.
    pub configuration: &'a Configuration,
    /// Its seeds.
    pub seeds: &'a [Seed],
}

/// Which tables are loaded.
#[derive(Clone, Copy, Default)]
pub struct Wanted<'w> {
    /// The lowercase names the models read them by; `None` for every declared one.
    pub tables: Option<&'w BTreeSet<String>>,
    /// Those that loaded well since then are not loaded again: this run goes on with the loads of
    /// an earlier one (MG-REQ-0753.5).
    pub since: Option<Timestamp>,
}

/// The store the loads write through, with its latest version.
pub struct InputStores<'a> {
    /// The storage adapter of the store.
    pub store: Box<dyn StorageAdapter + 'a>,
    /// Its latest version; `None` before its first commit.
    pub version: Option<VersionRef>,
    /// The key of pseudonyms, resolved once before any source is read; `None` when no
    /// decision pseudonymizes (MG-REQ-1033.1).
    pub pii_key: Option<PiiKey>,
    /// The witness of the secret values the process read, which checks every mark written
    /// (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
    /// Why nothing of a source is read, by the name of the source (MG-REQ-0756.3).
    pub stopped: BTreeMap<String, StepFailure>,
}

/// Attaches one source read-only, with the care the environment puts on it.
pub type Attach<'f> = dyn FnMut(&Source, &SourceCare) -> Result<AttachedSource, StepFailure> + 'f;

/// The loads of one run.
pub struct RawLoads<'a> {
    items: Vec<Item<'a>>,
    /// The loader of the extractions; emptied by [`RawLoads::end`], which releases the store and
    /// the attached sources.
    loader: Rc<RefCell<Option<Loader<'a>>>>,
    detected: Rc<RefCell<Detected>>,
    report: Rc<RefCell<LoadReport>>,
    committed: recording::Committed,
    direct: Direct,
}

impl<'a> RawLoads<'a> {
    /// The loads of the tables and seeds `wanted` of `project`. They write through
    /// `stores`, and `attach` attaches each source once, at its first load. What unfinished loads
    /// kept of tables no longer declared is deleted (MG-REQ-0469.4).
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Raw`] when what unfinished loads kept cannot be deleted.
    pub fn with_stores(
        ports: &InputPorts<'a>,
        project: Loadable<'a>,
        wanted: Wanted<'_>,
        stores: InputStores<'a>,
        attach: Box<Attach<'a>>,
    ) -> Result<Self, InputError> {
        let items = chosen(project.configuration, project.seeds, wanted.tables);
        let loads = ports.work.join(LOADS_FOLDER);
        let sources = project.configuration.sources.iter();
        let declared: Vec<(String, String)> = sources
            .flat_map(|source| {
                let tables = declared_tables(source).into_iter();
                tables.map(|table| (source.name.clone(), table.name))
            })
            .collect();
        // A connection whose file has an error keeps what its loads read.
        let sources = &project.configuration.sources;
        let known = |name: &String| sources.iter().any(|it| it.name == *name);
        if stores.stopped.keys().all(known) {
            prune_parts(ports.files, &loads, &declared)
                .map_err(|error| InputError::Raw(RawError::Kept(error)))?;
        }
        let recorded = items
            .iter()
            .map(Item::recorded)
            .chain(declared.iter().cloned());
        let registries = registries(recorded.collect());
        let stores = RunStores {
            store: Deferred::new(stores.store, stores.version, registries),
            committed: recording::Committed::default(),
            direct: Direct::default(),
            pii_key: stores.pii_key,
            witness: stores.witness,
            parts: loads.join(ports.environment),
            stopped: stores.stopped,
        };
        let loader = Loader::new(*ports, (project, wanted.since), stores, attach);
        Ok(Self {
            items,
            committed: recording::Committed::clone(&loader.stores.committed),
            direct: Direct::clone(&loader.stores.direct),
            detected: Rc::clone(&loader.detected),
            report: Rc::clone(&loader.report),
            loader: Rc::new(RefCell::new(Some(loader))),
        })
    }

    /// The extractions, one per table and seed, in order: the tables of each source, in the
    /// order of the configuration, then the seeds. Each can run again after it failed.
    #[must_use]
    pub fn extractions(&self) -> Vec<Extraction<'a>> {
        let extraction = |item: &Item<'a>| {
            let loader = Rc::clone(&self.loader);
            let (item, table) = (item.clone(), item.table());
            let source = item.recorded().0;
            Extraction::new(source, table.clone(), move |cancel| {
                match loader.borrow_mut().as_mut() {
                    Some(open) => open.load(&item, cancel),
                    None => Err(StepFailure {
                        rule: None,
                        name: table.clone(),
                        code: None,
                        message: text!("load-stores-released"),
                    }),
                }
            })
        };
        self.items.iter().map(extraction).collect()
    }

    /// Releases the sources while a run waits to try a table again: a file of DuckDB that a session
    /// reads is closed to the program that writes it.
    pub fn rest(&self) {
        if let Some(open) = self.loader.borrow_mut().as_mut() {
            open.rest();
        }
    }

    /// How the loads of each of `tables`, by its lowercase name `raw.<table>`, go now.
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Raw`] when the store cannot be read.
    pub fn states(
        &self,
        tables: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, TableState>, InputError> {
        match self.loader.borrow().as_ref() {
            Some(open) => open.states(tables).map_err(InputError::Raw),
            None => Ok(BTreeMap::new()),
        }
    }

    /// The last complete raw that a run recorded (MG-REQ-0757.3).
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Raw`] when the store cannot be read.
    pub fn last_complete(&self) -> Result<Option<CompleteRaw>, InputError> {
        let loader = self.loader.borrow();
        let found = loader.as_ref().map(Loader::last_complete).transpose();
        found.map(Option::flatten).map_err(InputError::Raw)
    }

    /// Ends the loads: commits the marks of those that changed nothing (MG-REQ-1355.2), with
    /// a complete raw when every load the models need ended well: `complete` holds the lowercase
    /// names the models read, and the tables that a person goes on without (MG-REQ-0757.3).
    /// Releases the store and the sources, so that no file of theirs is still open when the
    /// segments attach it and the sources read-only: Windows keeps a file a session opened for
    /// writing locked against any other. Returns the version of the store that holds raw as the
    /// loads left it; `None` when nothing was ever written.
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Raw`] when they cannot be committed.
    pub fn end(
        &self,
        complete: Option<(&BTreeSet<String>, &BTreeSet<String>)>,
    ) -> Result<Option<VersionRef>, InputError> {
        match self.loader.borrow_mut().take() {
            Some(mut open) => open.end(complete).map_err(InputError::Raw),
            None => Ok(None),
        }
    }

    /// The raw token of each table the extractions run so far read from a source with
    /// `raw = false`, by its lowercase name `raw.<table>`: the store keeps no mark of such a
    /// load, and each one gives a new token (MG-REQ-0711.1).
    #[must_use]
    pub fn direct_tokens(&self) -> BTreeMap<String, String> {
        self.direct.borrow().clone()
    }

    /// What the PII detector reported of the extractions run so far: the columns held and
    /// those that passed, for the run report (MG-REQ-0406.2, MG-REQ-0406.3).
    #[must_use]
    pub fn detected(&self) -> Detected {
        self.detected.borrow().clone()
    }

    /// The other report lines of the extractions run so far, and their warnings of very
    /// late rows (MG-REQ-0408, MG-REQ-0420, MG-REQ-0452.5).
    #[must_use]
    pub fn reported(&self) -> LoadReport {
        self.report.borrow().clone()
    }

    /// The `mergus.loads` row of each load registry row the extractions committed so far, in
    /// order, without its `run_id` (MG-REQ-1102.2). When they did not end, the rows of the loads
    /// that changed nothing are committed first (MG-REQ-1355.2); they are left out when they
    /// cannot be.
    #[must_use]
    pub fn committed_loads(&self) -> Vec<Map<String, Value>> {
        if let Ok(mut held) = self.loader.try_borrow_mut()
            && let Some(open) = held.as_mut()
        {
            open.flush().ok();
        }
        let committed = self.committed.lock();
        committed.unwrap_or_else(PoisonError::into_inner).clone()
    }
}
