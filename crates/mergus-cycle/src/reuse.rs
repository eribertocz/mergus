//! Reuse from `prod` (MG-REQ-1202, MG-REQ-1203): an environment other than `prod` reads the
//! current `prod` manifest when it plans, skips each gold model whose definition equals its
//! entry there, reads that entry's pinned version for the models it computes, and never
//! writes a physical table that manifest names.

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::ipc::writer::FileWriter;
use mergus_adapter::{AdapterError, VersionRef};
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeSession, SqlCatalog};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_load::store_of;
use mergus_plan::{Plan, Storage, physical_name};
use mergus_ports::{Clock, Database, DuckLakeAccess, FileSystem};
use mergus_project::{Configuration, Layout, Model, PROD, Source, is_dev};
use mergus_publish::{
    PROD_UNREADABLE, Previous, ProdUnreadable, placed_today, prod_warehouse, published_in,
};
use mergus_security::PiiDecisions;
use mergus_source::declared_tables;

use crate::CyclePorts;

mod reused;

pub use reused::{Reuse, reused};

/// The code of a plan of an environment other than `prod` that would write a physical
/// table the current `prod` manifest names (MG-REQ-1202.2).
pub const SHARED_TABLE: &str = "MG-1202";

/// The code of the warning of a run that both reuses `prod` entries and computes gold
/// models, and so publishes nothing in this phase (MG-REQ-1203.5).
pub const MIXED_RUN: &str = "MG-1205";

/// A plan that both reuses `prod` entries and computes gold models (MG-REQ-1203.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixedRun {
    /// The gold models it reuses, in plan order.
    pub reused: Vec<String>,
    /// The gold models it computes, in plan order.
    pub computed: Vec<String>,
}

impl MixedRun {
    /// The message of the `MG-1205` warning, naming the reused and the computed models.
    #[must_use]
    pub fn message(&self) -> Text {
        let names = |models: &[String]| {
            models
                .iter()
                .map(|model| format!("`{model}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        text!(
            "cycle-mixed-run",
            reused = names(&self.reused),
            computed = names(&self.computed)
        )
    }
}

/// The [`MixedRun`] of `plan` when it both reuses a `prod` entry and computes a gold model;
/// `None` when it only reuses, or only computes, and publishes as usual (MG-REQ-1203.5).
#[must_use]
pub fn mixed_run(plan: &Plan) -> Option<MixedRun> {
    let gold = plan
        .document()
        .steps
        .iter()
        .filter(|step| plan.storage(&step.model) == Some(Storage::Published));
    let (reused, computed): (Vec<_>, Vec<_>) = gold
        .filter(|step| plan.reused(&step.model) || step.action == StepAction::Compute)
        .map(|step| step.model.clone())
        .partition(|model| plan.reused(model));
    (!reused.is_empty() && !computed.is_empty()).then_some(MixedRun { reused, computed })
}

/// Why reusing `prod` failed.
#[derive(Debug, thiserror::Error)]
pub enum ReuseError {
    /// `prod` cannot be read.
    ProdUnreadable(#[from] ProdUnreadable),
    /// The plan would write a physical table of the current `prod` manifest
    /// (MG-REQ-1202.2).
    SharedTable {
        /// The model.
        model: String,
        /// The physical table.
        physical: String,
    },
}

impl ReuseError {
    /// The `MG-####` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::ProdUnreadable(_) => PROD_UNREADABLE,
            Self::SharedTable { .. } => SHARED_TABLE,
        }
    }
}

impl Told for ReuseError {
    fn text(&self) -> Text {
        match self {
            Self::ProdUnreadable(error) => error.text(),
            Self::SharedTable { model, physical } => text!("cycle-shared-table", model, physical),
        }
    }
}

displayed!(ReuseError);

/// Whether the store of `environment` of `configuration` is `prod`'s (MG-REQ-1206.2): an
/// environment other than `prod` that then publishes into the `prod` store (MG-REQ-1209).
/// `false` for `prod` itself, and for a `dev-*` one, which has its own (MG-REQ-1205.1).
#[must_use]
pub fn shares_prod_gold(configuration: &Configuration, environment: &str) -> bool {
    if environment == PROD {
        return false;
    }
    let Ok(selected) = configuration.for_environment(environment) else {
        return false;
    };
    // Two stores are the same whatever the folder of the project is.
    let root = Path::new("");
    !is_dev(environment) && selected.warehouse(root) == prod_warehouse(configuration, root)
}

/// The current `prod` manifest of the project at `root` with `configuration`, through the
/// pointer `envs/prod/latest` of the store of `prod` (MG-REQ-1203.1); `None` when `prod` has never
/// published.
///
/// # Errors
///
/// Fails with [`ReuseError::ProdUnreadable`] when the pointer or the manifest cannot be
/// read (MG-REQ-1203.3).
pub fn prod_manifest(
    ports: &CyclePorts<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<Option<MergusManifest>, ReuseError> {
    let warehouse = prod_warehouse(configuration, root);
    let catalog = published_in(ports.files, &warehouse);
    let previous = Previous::read(&catalog, PROD).map_err(|error| ProdUnreadable {
        location: warehouse.location.display().to_string(),
        reason: error.text(),
    })?;
    let manifest = previous.map(|previous| previous.manifest().clone());
    // MG-REQ-0530.2, MG-REQ-0535: the store may have moved since it was published. Without the value
    // of its secret nothing of it is read, and what reads it says so.
    let prod = configuration.for_environment(PROD).ok();
    let secrets = ports.catalog_secrets();
    let store = prod.and_then(|prod| store_of(&prod, root, &secrets, ports.files).ok());
    Ok(manifest.map(|manifest| match &store {
        Some(store) => placed_today(manifest, &store.catalog),
        None => manifest,
    }))
}

/// The name of each model of `layout` that is published.
fn published(layout: &Layout) -> BTreeSet<&str> {
    let models = layout.models.iter().map(|model| model.name.as_str());
    models.filter(|name| Model::is_published(name)).collect()
}

/// The definition of each gold model of `layout` in the `prod` manifest `prod`, by model name:
/// the plan skips each model whose own definition equals it (MG-REQ-1203.2). An entry
/// without a definition is not reused (MG-REQ-1201.5).
#[must_use]
pub fn reused_definitions(layout: &Layout, prod: &MergusManifest) -> BTreeMap<String, String> {
    published(layout)
        .into_iter()
        .filter_map(|name| {
            let entry = prod.tables.iter().find(|table| table.name == name)?;
            Some((name.to_owned(), entry.definition.clone()?))
        })
        .collect()
}

/// Those of `models`, each with the tables it reads, that a `dev-*` environment never reuses
/// from `prod`: those that read, directly or through other models, a raw table with a column
/// decided `pseudonymize` or `allow` in `sources`, whose values its own raw holds under its own key (MG-REQ-1203.6).
#[must_use]
pub fn masked_models(models: &[(&str, &[String])], sources: &[Source]) -> BTreeSet<String> {
    let mut masked: BTreeSet<String> = BTreeSet::new();
    for source in sources {
        let decisions = PiiDecisions::of(source);
        for table in declared_tables(source) {
            let held = decisions.table(&table.name);
            if held.values().any(|decision| decision.label().is_some()) {
                let names = table.raw();
                masked.extend([names.current, names.changes].map(|name| name.to_lowercase()));
            }
        }
    }
    let mut own = BTreeSet::new();
    loop {
        let reads =
            |input: &String| masked.contains(&input.to_lowercase()) || own.contains(input.as_str());
        let found: BTreeSet<String> = models
            .iter()
            .filter(|(_, inputs)| inputs.iter().any(reads))
            .map(|(name, _)| (*name).to_owned())
            .collect();
        // Each round holds what the one before held.
        if found.len() == own.len() {
            return own;
        }
        own = found;
    }
}

/// Checks that `plan`, of the models of `layout`, writes no physical table the `prod`
/// manifest `prod` names: every gold model it does not reuse would be written under its own
/// physical table (MG-REQ-1202.1).
///
/// # Errors
///
/// Fails with [`ReuseError::SharedTable`] for the first such model in plan order
/// (MG-REQ-1202.2).
pub fn check_shared_writes(
    layout: &Layout,
    plan: &Plan,
    prod: &MergusManifest,
) -> Result<(), ReuseError> {
    let names = published(layout);
    let shared: BTreeSet<&str> = prod.tables.iter().map(|t| t.physical.as_str()).collect();
    for step in &plan.document().steps {
        if plan.reused(&step.model) {
            continue;
        }
        let Some(definition) = plan.definition(&step.model) else {
            continue;
        };
        if !names.contains(step.model.as_str()) {
            continue;
        }
        let physical = physical_name(&step.model, definition);
        if shared.contains(physical.as_str()) {
            return Err(ReuseError::SharedTable {
                model: step.model.clone(),
                physical,
            });
        }
    }
    Ok(())
}

/// The entry of the `prod` manifest `prod` that the reused step of `model` copies, by the
/// published name of `model` in `layout`.
#[must_use]
pub fn reused_entry<'m>(
    layout: &Layout,
    prod: &'m MergusManifest,
    model: &str,
) -> Option<&'m Table> {
    let published = published(layout);
    let mut tables = prod.tables.iter();
    tables.find(|table| table.name == model && published.contains(model))
}

/// The project as `prod` sees it, which [`read_reused`] reads the `prod` gold of.
#[derive(Clone, Copy, Debug)]
pub struct ProdProject<'a> {
    /// The project root.
    pub root: &'a Path,
    /// Its configuration, whatever environment is selected.
    pub configuration: &'a Configuration,
    /// Its layout.
    pub layout: &'a Layout,
}

/// What [`read_reused`] reads through.
pub struct ReusePorts<'a> {
    /// The files of the `prod` catalog and of the run's scratch directory.
    pub files: &'a dyn FileSystem,
    /// The DuckDB the `prod` catalog is attached on.
    pub database: &'a dyn Database,
    /// The clock of the DuckLake adapter, which a read does not use.
    pub clock: Arc<dyn Clock>,
    /// The store of `prod`.
    pub store: &'a SqlCatalog,
}

/// Reads, into the run's `scratch` directory, the pinned version of each reused gold model
/// of `plan` that a computed step reads, or that a test of the run names, one of `tested`
/// (MG-REQ-0803.4), from the `prod` gold of `project` (MG-REQ-1203.2), and returns each file by
/// model. Reads nothing when none is.
///
/// # Errors
///
/// Fails with [`ReuseError::ProdUnreadable`] when the `prod` gold cannot be attached or a
/// pinned version cannot be read.
pub fn read_reused(
    ports: &ReusePorts<'_>,
    project: ProdProject<'_>,
    plan: &Plan,
    (prod, tested): (&MergusManifest, &BTreeSet<String>),
    scratch: &Path,
) -> Result<BTreeMap<String, PathBuf>, ReuseError> {
    let steps = &plan.document().steps;
    let wanted: BTreeSet<&str> = steps
        .iter()
        .filter(|step| step.action == StepAction::Compute)
        .flat_map(|step| step.inputs.iter().map(String::as_str))
        .chain(tested.iter().map(String::as_str))
        .filter(|input| plan.reused(input))
        .collect();
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let unreadable = |reason: Text| {
        ReuseError::from(ProdUnreadable {
            location: ports.store.name.clone(),
            reason,
        })
    };
    let adapter = prod_adapter(ports).map_err(|error| unreadable(error.text()))?;
    let warehouse = prod_warehouse(project.configuration, project.root);
    let store = published_in(ports.files, &warehouse);
    let directory = scratch.join("pinned");
    ports
        .files
        .create_dir_all(&directory)
        .map_err(|error| unreadable(error.text()))?;
    let mut results = BTreeMap::new();
    for model in wanted {
        let entry = reused_entry(project.layout, prod, model)
            .ok_or_else(|| unreadable(text!("cycle-no-entry", model)))?;
        let version = entry
            .pin
            .snapshot_id
            .clone()
            .ok_or_else(|| unreadable(text!("cycle-no-pin", name = &entry.name)))?;
        let stream = store
            .read_pinned(&adapter, PROD, &entry.physical, &VersionRef::new(version))
            .map_err(|error| unreadable(error.text()))?;
        let path = directory.join(format!("{model}.arrow"));
        write_ipc(ports.files, &path, stream).map_err(unreadable)?;
        results.insert(model.to_owned(), path);
    }
    Ok(results)
}

/// The adapter of the store of `prod`, attached only to read it.
fn prod_adapter(ports: &ReusePorts<'_>) -> Result<DuckLakeAdapter, AdapterError> {
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    let session = DuckLakeSession::open(ports.database, &ports.store.catalog, &access)?;
    Ok(DuckLakeAdapter::on(session, Arc::clone(&ports.clock)))
}

/// Writes the batches of `stream` to the Arrow IPC file `path`.
fn write_ipc(
    files: &dyn FileSystem,
    path: &Path,
    stream: mergus_adapter::BatchStream,
) -> Result<(), Text> {
    let schema = stream.schema();
    let target = files
        .create(path)
        .map_err(|error| error.text::<Text, _>())?;
    let mut writer =
        FileWriter::try_new(target, &schema).map_err(|error| Text::verbatim(error.to_string()))?;
    for batch in stream {
        let batch = batch.map_err(|error| Text::verbatim(error.to_string()))?;
        writer
            .write(&batch)
            .map_err(|error| Text::verbatim(error.to_string()))?;
    }
    writer
        .finish()
        .map_err(|error| Text::verbatim(error.to_string()))
}
