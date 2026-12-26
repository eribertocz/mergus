//! The inputs of a run: the raw tables and seeds its plan reads, extracted before any
//! segment runs (MG-REQ-0704), with the columns each one gives the models that read it.
//!
//! [`RunInputs::open`] is the one entry point: it opens raw and ops encrypted, attaches each
//! source the plan reads, and gives the [`Extraction`]s of stage 5, in order:
//!
//! - each copied table of a source that keeps raw, loaded by chunks with [`crate::load_table`];
//! - each table of a `files` source, loaded file by file with [`crate::load_files`];
//! - each table of a source with `raw = false`, recorded `raw_off` with
//!   [`crate::load_raw_off`]; nothing is written to raw (MG-REQ-0517.1);
//! - each seed, cast to its declared types and loaded as `raw.seed__<name>`, source `seed`,
//!   with its hash as `watermark_after`; a seed whose hash is the one of its last load is not
//!   loaded again (MG-REQ-0645).
//!
//! Every load chains the versions of raw and ops from the one before it.

mod described;
mod error;
mod load;
mod open;
mod planned;
mod recording;
mod registries;
mod seed;
mod seed_csv;
mod sheets;
mod tokens;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::rc::Rc;

use mergus_adapter::{Deferred, StorageAdapter, VersionRef};
use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, StepFailure};
use mergus_ports::{Clock, Database, FileSystem, Random, ResultColumn};
use mergus_project::{ReadProject, Source};
use mergus_security::{PiiKey, Witness};
use mergus_source::{AttachedSource, LateRows, SourceCare};

use crate::{Detected, Extraction, RAW_ALIAS, SqlCatalog};

pub use error::InputError;
pub use open::{CatalogSecrets, catalog_connection, create_catalog_directory};

use described::{described, described_files, raw_columns};
use load::{Loader, RunStores};
pub(crate) use planned::file_location;
use planned::{Item, planned};
pub(crate) use registries::Registries;
use registries::registries;
pub use tokens::written;

/// What the loads of a run report besides the PII detector.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// The report lines, in the order of the loads: each name stored under a numbered raw
    /// name (MG-REQ-0408, MG-REQ-0455.3), and `no files match <globs>` for a file table no
    /// file matches (MG-REQ-0452.5).
    pub lines: Vec<String>,
    /// The very late rows each `compare` found, each an `MG-0412` warning (MG-REQ-0420).
    pub late: Vec<LateRows>,
}

/// The ports the inputs of a run use.
#[derive(Clone, Copy)]
pub struct InputPorts<'a> {
    /// The DuckDB that casts the seeds.
    pub database: &'a dyn Database,
    /// The project's files, which hold the seeds.
    pub files: &'a dyn FileSystem,
    /// The wall clock: `_extracted_at` and the duration of each load.
    pub clock: &'a dyn Clock,
    /// The bits of each new load id.
    pub random: &'a dyn Random,
    /// The environment the run plans for, which sets the load put on each source
    /// (MG-REQ-0427).
    pub environment: &'a str,
}

/// The stores the loads write through, with their latest versions.
pub struct InputStores<'a> {
    /// The storage adapter of raw.
    pub raw: Box<dyn StorageAdapter + 'a>,
    /// The storage adapter of ops, which holds `ops.loads`.
    pub ops: Box<dyn StorageAdapter + 'a>,
    /// The latest version of raw; `None` before its first commit.
    pub raw_version: Option<VersionRef>,
    /// The latest version of ops; `None` before its first commit.
    pub ops_version: Option<VersionRef>,
    /// The key of pseudonyms, resolved once before any source is read; `None` when no
    /// decision pseudonymizes (MG-REQ-1033.1).
    pub pii_key: Option<PiiKey>,
    /// The witness of the secret values the process read, which checks every row written to
    /// ops (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
}

/// A table of a source with `raw = false`, which the models that read it read from the
/// source itself, under the name of its raw table (MG-REQ-0517).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawOffTable {
    /// The name the models read it by, `raw.<source>__<table>`.
    pub table: String,
    /// The source.
    pub source: String,
    /// The declared table of the source.
    pub source_table: String,
}

/// `stores` as the loads of `items` use them.
fn run_stores<'a>(stores: InputStores<'a>, items: &[Item<'_>]) -> RunStores<'a> {
    let registries = registries(items.iter().map(Item::recorded).collect());
    RunStores {
        raw: stores.raw,
        ops: Deferred::new(stores.ops, stores.ops_version, registries),
        committed: recording::Committed::default(),
        raw_version: stores.raw_version,
        pii_key: stores.pii_key,
        witness: stores.witness,
        resumed: false,
    }
}

/// Attaches one source read-only, with the care the environment puts on it.
pub type Attach<'f> = dyn FnMut(&Source, &SourceCare) -> Result<AttachedSource, StepFailure> + 'f;

/// The inputs of one run.
pub struct RunInputs<'a> {
    items: Vec<Item<'a>>,
    columns: BTreeMap<String, Vec<ResultColumn>>,
    raw_off: Vec<RawOffTable>,
    /// The loader of the extractions; emptied by the last one, which releases the stores
    /// and the attached sources.
    loader: Option<Rc<RefCell<Option<Loader<'a>>>>>,
    /// What the PII detector reported of the extractions run so far (MG-REQ-0406).
    detected: Rc<RefCell<Detected>>,
    /// What the other report lines of the extractions run so far say.
    report: Rc<RefCell<LoadReport>>,
    /// The `ops.loads` rows of the registry rows the extractions committed (MG-REQ-1102.2).
    committed: recording::Committed,
}

impl<'a> RunInputs<'a> {
    /// The inputs of `plan`, whose stores are `stores`: attaches each source of a table the
    /// plan reads with `attach`, and reads the columns of each such table.
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Source`] when a source cannot be attached or described.
    pub fn with_stores(
        ports: &InputPorts<'a>,
        project: &'a ReadProject,
        plan: &Plan,
        stores: InputStores<'a>,
        attach: &mut Attach<'_>,
    ) -> Result<Self, InputError> {
        let items = planned(project, plan);
        let mut stores = run_stores(stores, &items);
        let committed = recording::Committed::clone(&stores.committed);
        let mut attached: BTreeMap<String, AttachedSource> = BTreeMap::new();
        let (mut columns, mut raw_off) = (BTreeMap::new(), Vec::new());
        for item in &items {
            let found = match item {
                Item::Seed(seed) => seed.columns.clone(),
                Item::Table { source, table, .. } if file_location(source).is_some() => {
                    described_files(ports, &project.root, &mut stores, (source, table))?
                }
                Item::Table { source, table, raw } => {
                    let care = SourceCare::of(source, ports.environment);
                    let connected = match attached.entry(source.name.clone()) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => {
                            entry.insert(attach(source, &care).map_err(InputError::Source)?)
                        }
                    };
                    let found = described(connected, item, *raw, stores.pii_key.as_ref())?;
                    if !raw {
                        raw_off.push(RawOffTable {
                            table: item.table(),
                            source: source.name.clone(),
                            source_table: table.name.clone(),
                        });
                    }
                    found
                }
            };
            columns.extend(item.names().into_iter().map(|name| (name, found.clone())));
        }
        let loader = Loader::new(*ports, project, stores, attached);
        Ok(Self {
            items,
            columns,
            raw_off,
            committed,
            detected: Rc::clone(&loader.detected),
            report: Rc::clone(&loader.report),
            loader: Some(Rc::new(RefCell::new(Some(loader)))),
        })
    }

    /// The inputs of `plan` for a preview (MG-REQ-0680), which loads nothing: the tables and
    /// seeds of raw as the last loads left them in the catalog `raw`, `None` without a raw zone,
    /// and those of a source with `raw = false` as `attach` finds them. A table that
    /// was never loaded has no [`RunInputs::columns`].
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Source`] when a source cannot be attached or described, or
    /// raw cannot be read.
    pub fn as_loaded(
        ports: &InputPorts<'a>,
        project: &'a ReadProject,
        plan: &Plan,
        raw: Option<&SqlCatalog>,
        attach: &mut Attach<'_>,
    ) -> Result<Self, InputError> {
        let mut inputs = Self::none();
        inputs.items = planned(project, plan);
        let mut loaded = Vec::new();
        for item in &inputs.items {
            let Item::Table {
                source,
                table,
                raw: false,
            } = item
            else {
                loaded.extend(item.names());
                continue;
            };
            let care = SourceCare::of(source, ports.environment);
            let mut attached = attach(source, &care).map_err(InputError::Source)?;
            let found = described(&mut attached, item, false, None)?;
            inputs.columns.insert(item.table(), found);
            inputs.raw_off.push(RawOffTable {
                table: item.table(),
                source: source.name.clone(),
                source_table: table.name.clone(),
            });
        }
        let raw = raw.filter(|_| {
            // A catalog that was never written has no table, and nothing of it is created.
            zone_storage(&project.configuration)
                .iter()
                .filter(|storage| storage.zone == Zone::Raw)
                .any(|storage| written(ports.files, &project.root, &storage.catalog))
        });
        if let (Some(raw), false) = (raw, loaded.is_empty()) {
            let found = raw_columns(ports.database, raw, &loaded).map_err(|error| {
                InputError::Source(StepFailure {
                    name: RAW_ALIAS.to_owned(),
                    code: error.code(),
                    message: raw.redact(&error.to_string()),
                })
            })?;
            inputs.columns.extend(found);
        }
        Ok(inputs)
    }

    /// The columns of each raw table and seed the plan reads, by its lowercase name
    /// `raw.<table>`: a source's own, then the four metadata columns, for a table kept in
    /// raw, under its name and that of its `__changes`; the source's own for a source with
    /// `raw = false`; the declared ones for a seed.
    #[must_use]
    pub fn columns(&self) -> &BTreeMap<String, Vec<ResultColumn>> {
        &self.columns
    }

    /// The tables the plan reads from sources with `raw = false`.
    #[must_use]
    pub fn raw_off(&self) -> &[RawOffTable] {
        &self.raw_off
    }

    /// The raw tables the computed steps of `plan` read from DuckLake, each `raw.<table>`,
    /// whose files [`crate::measure_raw`] sums (MG-REQ-0718.2): a `skip` step reads nothing,
    /// and a table of a source with `raw = false` is read from the source.
    #[must_use]
    pub fn scanned(&self, plan: &Plan) -> Vec<String> {
        let read: std::collections::BTreeSet<String> = plan
            .document()
            .steps
            .iter()
            .filter(|step| step.action == StepAction::Compute)
            .flat_map(|step| step.inputs.iter())
            .map(|input| input.to_lowercase())
            .collect();
        self.items
            .iter()
            .filter(|item| !matches!(item, Item::Table { raw: false, .. }))
            .flat_map(Item::names)
            .filter(|name| read.contains(name))
            .collect()
    }

    /// The extractions of stage 5, one per table and seed the plan reads, in order: the
    /// tables of each source, in the order of the configuration, then the seeds.
    ///
    /// The last one, once it ran, releases raw, ops and the sources attached for the
    /// extractions, so that no file of theirs is still open when the snapshot of raw is taken
    /// and the segments attach raw and the sources read-only: Windows keeps a file a session
    /// opened for writing locked against any other.
    #[must_use]
    pub fn extractions(&self) -> Vec<Extraction<'a>> {
        let Some(loader) = &self.loader else {
            return Vec::new();
        };
        let last = self.items.len().saturating_sub(1);
        self.items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let loader = Rc::clone(loader);
                let item = item.clone();
                let extraction: Extraction<'a> = Box::new(move |cancel| {
                    let mut held = loader.borrow_mut();
                    let loaded = match held.as_mut() {
                        Some(open) => open.load(&item, cancel, index == last),
                        None => Err(StepFailure {
                            name: item.table(),
                            code: None,
                            message: "internal error: the stores of the run are released"
                                .to_owned(),
                        }),
                    };
                    if index == last {
                        *held = None;
                    }
                    loaded
                });
                extraction
            })
            .collect()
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

    /// The `ops.loads` row of each load registry row the extractions committed so far, in
    /// order, without its `run_id` (MG-REQ-1102.2). When the extractions stopped before the last
    /// one, the rows of the loads that changed nothing are committed first (MG-REQ-1355.2); they
    /// are left out when they cannot be.
    #[must_use]
    pub fn committed_loads(&self) -> Vec<serde_json::Map<String, serde_json::Value>> {
        if let Some(Ok(mut held)) = self.loader.as_ref().map(|loader| loader.try_borrow_mut())
            && let Some(open) = held.as_mut()
        {
            open.flush().ok();
        }
        self.committed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Inputs that extract nothing, for a plan that reads no raw table or seed.
    fn none() -> Self {
        Self {
            items: Vec::new(),
            columns: BTreeMap::new(),
            raw_off: Vec::new(),
            loader: None,
            detected: Rc::default(),
            report: Rc::default(),
            committed: recording::Committed::default(),
        }
    }
}
