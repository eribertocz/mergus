//! Reuse from `prod` (MG-REQ-1202, MG-REQ-1203): an environment other than `prod` reads the
//! current `prod` manifest when it plans, skips each gold model whose definition equals its
//! entry there, reads that entry's pinned version for the models it computes, and never
//! writes a physical table that manifest names.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::ipc::writer::FileWriter;
use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeSession};
use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, Storage, physical_name};
use mergus_ports::{Clock, Database, FileSystem};
use mergus_project::{Configuration, Layout, PROD, Source};
use mergus_security::PiiDecisions;
use mergus_source::declared_tables;

use crate::encrypted::Encrypted;
use crate::stage6::{gold_catalog, resolve};
use crate::{Previous, Zone, ZoneStorage, zone_storage};

/// The code of a plan of an environment other than `prod` that would write a physical
/// table the current `prod` manifest names (MG-REQ-1202.2).
pub const SHARED_TABLE: &str = "MG-1202";

/// The code of a `prod` gold location that cannot be read (MG-REQ-1203.3).
pub const PROD_UNREADABLE: &str = "MG-1203";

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
    pub fn message(&self) -> String {
        let names = |models: &[String]| {
            models
                .iter()
                .map(|model| format!("`{model}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "the run reuses the `prod` entries of {} and computes {}; until phase 0.13 such a run \
             publishes nothing: its results stay as candidates in work",
            names(&self.reused),
            names(&self.computed)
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

/// Whether the run of `plan` in `environment` of `configuration`, that of every environment,
/// publishes: it has a gold, and is no [`MixedRun`] unless that gold is `prod`'s
/// (MG-REQ-0719.5, MG-REQ-1203.5).
#[must_use]
pub fn publishes(configuration: &Configuration, environment: &str, plan: &Plan) -> bool {
    let Ok(selected) = configuration.for_environment(environment) else {
        return false;
    };
    let zones = zone_storage(&selected);
    zones.iter().any(|storage| storage.zone == Zone::Gold)
        && (shares_prod_gold(configuration, environment) || mixed_run(plan).is_none())
}

/// Why reusing `prod` failed.
#[derive(Debug, thiserror::Error)]
pub enum ReuseError {
    /// The `prod` gold location, its pointer, its manifest or a pinned table cannot be read
    /// (MG-REQ-1203.3).
    #[error("the `prod` gold location `{location}` cannot be read: {reason}")]
    ProdUnreadable {
        /// The `prod` gold location.
        location: String,
        /// Why.
        reason: String,
    },
    /// The plan would write a physical table of the current `prod` manifest
    /// (MG-REQ-1202.2).
    #[error(
        "model `{model}` would write the physical table `{physical}`, which the current \
         `prod` manifest names; only `prod` writes it"
    )]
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
            Self::ProdUnreadable { .. } => PROD_UNREADABLE,
            Self::SharedTable { .. } => SHARED_TABLE,
        }
    }
}

/// The gold of `prod` of `configuration`: `[environments.prod].gold`, else `[gold]`
/// (MG-REQ-1206.2); `None` when it has none.
fn prod_gold(configuration: &Configuration) -> Option<ZoneStorage> {
    let configuration = configuration.for_environment(PROD).ok()?;
    zone_storage(&configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
}

/// The catalog of the `prod` gold of the project at `root` with `configuration`, whatever
/// environment is selected; `None` when `prod` has no gold.
pub(crate) fn prod_catalog<'f>(
    files: &'f dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Option<CatalogStore<'f>> {
    let gold = prod_gold(configuration)?;
    Some(CatalogStore::local(files, &resolve(root, &gold.location)))
}

/// Whether the gold of `environment` of `configuration` is `prod`'s (MG-REQ-1206.2): an
/// environment other than `prod` that then publishes into the `prod` store (MG-REQ-1209).
/// `false` for `prod` itself, and for an environment without a gold.
#[must_use]
pub fn shares_prod_gold(configuration: &Configuration, environment: &str) -> bool {
    if environment == PROD {
        return false;
    }
    let Ok(selected) = configuration.for_environment(environment) else {
        return false;
    };
    let gold = zone_storage(&selected)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold);
    gold.is_some() && gold == prod_gold(configuration)
}

/// The current `prod` manifest of the project at `root` with `configuration`, through the
/// pointer `envs/prod/latest` of the `prod` gold location (MG-REQ-1203.1); `None` when `prod`
/// has no gold or has never published.
///
/// # Errors
///
/// Fails with [`ReuseError::ProdUnreadable`] when the pointer or the manifest cannot be
/// read (MG-REQ-1203.3).
pub fn prod_manifest(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Result<Option<MergusManifest>, ReuseError> {
    let Some(gold) = prod_gold(configuration) else {
        return Ok(None);
    };
    let directory = resolve(root, &gold.location);
    let catalog = CatalogStore::local(files, &directory);
    let previous = Previous::read(&catalog, PROD).map_err(|error| ReuseError::ProdUnreadable {
        location: gold.location.clone(),
        reason: error.to_string(),
    })?;
    Ok(previous.map(|previous| previous.manifest().clone()))
}

/// The published name of each gold model of `layout`, by model name.
fn published(layout: &Layout) -> BTreeMap<&str, String> {
    layout
        .models
        .iter()
        .filter_map(|model| Some((model.name.as_str(), model.published_name()?)))
        .collect()
}

/// The definition of each gold model of `layout` in the `prod` manifest `prod`, by model name:
/// the plan skips each model whose own definition equals it (MG-REQ-1203.2). An entry
/// without a definition is not reused (MG-REQ-1201.5).
#[must_use]
pub fn reused_definitions(layout: &Layout, prod: &MergusManifest) -> BTreeMap<String, String> {
    published(layout)
        .into_iter()
        .filter_map(|(model, name)| {
            let entry = prod.tables.iter().find(|table| table.name == name)?;
            Some((model.to_owned(), entry.definition.clone()?))
        })
        .collect()
}

/// Those of `models`, each with the tables it reads, that a `dev-*` environment never reuses from `prod`: those that read,
/// directly or through other models, a raw table with a column decided `pseudonymize` or
/// `allow` in `sources`, whose values its own raw holds under its own key (MG-REQ-1203.6).
#[must_use]
pub fn masked_models(models: &[(&str, &[String])], sources: &[Source]) -> BTreeSet<String> {
    let mut masked: BTreeSet<String> = BTreeSet::new();
    for source in sources {
        let decisions = PiiDecisions::of(source);
        for table in declared_tables(source) {
            let held = decisions.table(&table.name);
            if held.values().any(|decision| decision.label().is_some()) {
                let names = table.raw(&source.name);
                masked.extend([names.current, names.changes].map(|name| name.to_lowercase()));
            }
        }
    }
    let mut own = BTreeSet::new();
    loop {
        let reads =
            |input: &String| masked.contains(&input.to_lowercase()) || own.contains(input.as_str());
        let found: Vec<String> = models
            .iter()
            .filter(|(name, inputs)| !own.contains(*name) && inputs.iter().any(reads))
            .map(|(name, _)| (*name).to_owned())
            .collect();
        if found.is_empty() {
            return own;
        }
        own.extend(found);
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
        let (Some(name), Some(definition)) =
            (names.get(step.model.as_str()), plan.definition(&step.model))
        else {
            continue;
        };
        let physical = physical_name(name, definition);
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
    let name = published(layout).remove(model)?;
    prod.tables.iter().find(|table| table.name == name)
}

/// The project as `prod` sees it, which [`read_reused`] reads the `prod` gold of.
#[derive(Clone, Copy)]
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
    /// The DuckDB the `prod` gold catalog is attached on.
    pub database: &'a dyn Database,
    /// The clock of the DuckLake adapter, which a read does not use.
    pub clock: Arc<dyn Clock>,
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
    let (Some(gold), false) = (prod_gold(project.configuration), wanted.is_empty()) else {
        return Ok(BTreeMap::new());
    };
    let unreadable = |reason: String| ReuseError::ProdUnreadable {
        location: gold.location.clone(),
        reason,
    };
    let adapter = prod_adapter(ports, project, &gold).map_err(&unreadable)?;
    let store = CatalogStore::local(ports.files, &resolve(project.root, &gold.location));
    let directory = scratch.join("pinned");
    ports
        .files
        .create_dir_all(&directory)
        .map_err(|error| unreadable(error.to_string()))?;
    let mut results = BTreeMap::new();
    for model in wanted {
        let entry = reused_entry(project.layout, prod, model)
            .ok_or_else(|| unreadable(format!("the manifest has no entry for `{model}`")))?;
        let version = entry
            .pin
            .snapshot_id
            .clone()
            .ok_or_else(|| unreadable(format!("`{}` has no pinned snapshot", entry.name)))?;
        let stream = store
            .read_pinned(&adapter, PROD, &entry.physical, &VersionRef::new(version))
            .map_err(|error| unreadable(error.to_string()))?;
        let path = directory.join(format!("{model}.arrow"));
        write_ipc(ports.files, &path, stream).map_err(unreadable)?;
        results.insert(model.to_owned(), path);
    }
    Ok(results)
}

/// The DuckLake adapter of the `prod` gold `gold` of `project`, attached encrypted when its
/// configuration says so (MG-REQ-1053.1).
fn prod_adapter(
    ports: &ReusePorts<'_>,
    project: ProdProject<'_>,
    gold: &ZoneStorage,
) -> Result<DuckLakeAdapter, String> {
    let catalog = gold_catalog(project.root, gold)?;
    let prod = project.configuration.for_environment(PROD).ok();
    let session = if prod.is_some_and(|config| config.gold_encrypted()) {
        DuckLakeSession::open(&Encrypted(ports.database), &catalog)
    } else {
        DuckLakeSession::open(ports.database, &catalog)
    }
    .map_err(|error| error.to_string())?;
    Ok(DuckLakeAdapter::on(session, Arc::clone(&ports.clock)))
}

/// Writes the batches of `stream` to the Arrow IPC file `path`.
fn write_ipc(
    files: &dyn FileSystem,
    path: &Path,
    stream: mergus_adapter::BatchStream,
) -> Result<(), String> {
    let schema = stream.schema();
    let target = files.create(path).map_err(|error| error.to_string())?;
    let mut writer = FileWriter::try_new(target, &schema).map_err(|error| error.to_string())?;
    for batch in stream {
        let batch = batch.map_err(|error| error.to_string())?;
        writer.write(&batch).map_err(|error| error.to_string())?;
    }
    writer.finish().map_err(|error| error.to_string())
}
