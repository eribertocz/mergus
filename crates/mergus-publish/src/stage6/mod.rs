//! Stage 6 of `mergus run` and `mergus backfill` (MG-REQ-0719): the gold models of the plan
//! published from their candidates through [`crate::publish`], with the tests, integrity
//! checks and catalog documents Mergus builds from the project and its Ossie model.

use mergus_contracts::Text;
mod candidate;
mod checks;
mod computed;
mod definitions;
mod documents;
#[cfg(test)]
mod duckdb_tests;
mod freshness;
mod gold;
#[cfg(test)]
mod gold_tests;
mod integrity;
mod intermediate;
#[cfg(test)]
mod options_tests;
mod outputs;
mod partitions;
mod pii;
mod place;
mod quality;
mod record;
mod results;
mod schema;
mod state;
mod summaries;
mod tables;
mod target;
#[cfg(test)]
mod tests;

use mergus_security::{PiiKey, Witness};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mergus_adapter_ducklake::{DuckLakeAdapter, SqlCatalog, manifest_location};
use mergus_catalog::{CatalogStore, DEFAULT_ROLLBACK_WINDOW};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, OlderInput};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, StepFailure};
use mergus_ports::{
    CancelToken, Clock, Database, DuckLakeCatalog, Environment, FileSystem, Process, Random,
    SqlParser,
};
use mergus_project::{PROD, ReadProject, Warehouse};

pub use record::{
    CheckEnded, ColumnProfile, MonitorHistory, NoRecorder, QualityRecord, QualityRecorder,
};
pub use results::{ResultPorts, StageTests, TestPlan};
pub use target::{PublishTarget, TargetError, publication_target, semantic_model, writable};

pub use gold::placed_today;
pub use intermediate::store_results;

use crate::published_in;
use crate::{
    Previous, PublicationStep, PublishError, Published, Results, SchemaForce, Stage6, publish,
};
use checks::ProjectChecks;
use place::ProdGold;

/// The ports and settings of the publication of one run.
pub struct RunPublication<'a> {
    /// The files of the project, of the catalog of a `local` or `shared` gold, and of the
    /// candidates.
    pub files: &'a dyn FileSystem,
    /// The DuckDB the gold adapter, the tests and the integrity checks run on.
    pub database: &'a dyn Database,
    /// The parser of the `expr` of the tests.
    pub parser: &'a dyn SqlParser,
    /// The child processes: Menura, which generates the integrity checks.
    pub process: &'a dyn Process,
    /// The environment Menura is found on the `PATH` of.
    pub environment_variables: &'a dyn Environment,
    /// The clock of `published_at` and of the time limit of the checks.
    pub clock: &'a dyn Clock,
    /// The clock of the gold adapter, which tells which snapshots are inside the rollback
    /// window.
    pub adapter_clock: Arc<dyn Clock>,
    /// The source of the manifest identifier.
    pub random: &'a dyn Random,
    /// The run's cancel token.
    pub cancel: &'a CancelToken,
    /// The run.
    pub run_id: &'a str,
    /// The environment whose pointer moves.
    pub environment: &'a str,
    /// The current `prod` manifest, for an environment other than `prod`: the plan's reused
    /// models are its entries, copied unchanged (MG-REQ-1202.1).
    pub prod: Option<&'a MergusManifest>,
    /// Whether the gold of the environment is `prod`'s (MG-REQ-1206.2): the entries of `prod`
    /// it reuses are then pinned at its new snapshot (MG-REQ-1209.1).
    pub shares_prod: bool,
    /// The commit the run was built from, as `mergus_cycle::source_commit` found it when the run
    /// planned (MG-REQ-1209.3).
    pub source_commit: Option<&'a str>,
    /// The Mergus version, as in the plan.
    pub mergus_version: &'a str,
    /// The work folder of the project, which holds the candidates.
    pub work: &'a Path,
    /// The run's scratch directory, where the candidate `catalog_schema` is written for
    /// Menura.
    pub scratch: &'a Path,
    /// The witness of the secret values the process read, which checks the catalog
    /// documents and the manifest before they are written (MG-REQ-0145); `None` checks
    /// nothing.
    pub witness: Option<&'a Witness>,
    /// Where the quality outputs of the run are reported as they end: the results of the
    /// tests and integrity checks, the samples of failing rows, the profiles and the
    /// monitors (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817, MG-REQ-0818).
    pub quality: &'a dyn QualityRecorder,
    /// The key of the pseudonyms of the environment, which a sampled `pii` value takes
    /// (MG-REQ-0815.4); `None` when it is not set: such a value is then stored null.
    pub pii_key: Option<&'a PiiKey>,
    /// Where the findings of a schema gate forced by `--force-schema` are reported; `None`
    /// when the run does not force it, so that the gate blocks (MG-REQ-0233).
    pub force_schema: Option<&'a dyn SchemaForce>,
    /// The publisher lease the run holds (MG-REQ-0734); `None` when it takes none.
    pub lease: Option<&'a dyn crate::PointerLease>,
    /// The reason of each table in breach at publication, by name (MG-REQ-0732.2).
    pub breaches: &'a std::collections::BTreeMap<String, String>,
    /// The tables of raw whose rows are of an earlier load than the others that each table comes
    /// from, by name (MG-REQ-0755.3).
    pub older: &'a BTreeMap<String, Vec<OlderInput>>,
    /// The tables whose changes a person accepted, although they break who reads them
    /// (MG-REQ-0668).
    pub accepted: &'a BTreeSet<String>,
    /// The `_extracted_at` of the newest load the run made of each raw table, which the
    /// `data_as_of` of the tables it writes comes from (MG-REQ-0259.1).
    pub extracted: &'a std::collections::BTreeMap<mergus_ops::RawTable, mergus_ports::Timestamp>,
    /// The result file of each model that the tests name (MG-REQ-0803.4), or that is written from
    /// the store and not from work, by model.
    pub named: &'a std::collections::BTreeMap<String, PathBuf>,
    /// Records what the blocking tests said of the results in work (MG-REQ-0803.3), or says why
    /// it cannot.
    pub judge: &'a dyn Fn(&JudgedResults<'_>) -> Result<(), Text>,
}

/// The stores a run of an environment uses (MG-REQ-0532).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stores {
    /// The one it publishes in.
    pub own: SqlCatalog,
    /// The one of `prod`, when it is another.
    pub prod: Option<SqlCatalog>,
    /// Where the store of `prod` is.
    pub prod_warehouse: Warehouse,
}

/// The results in work of a run, by what the blocking tests of its stage 6 said of them
/// (MG-REQ-0803.3). Those it reuses from `prod` are not its own, so they are not here.
pub struct JudgedResults<'a> {
    /// The fingerprint and the model of each that passed them.
    pub passed: Vec<(&'a str, &'a str)>,
    /// The fingerprint of each that failed one.
    pub failed: Vec<&'a String>,
}

/// Runs stage 6 of the run of `read`, whose stage 5 executed `plan` with no failed step,
/// into `target` (MG-REQ-0719). Each gold model it writes goes to the physical table of its
/// definition, which no earlier manifest of the environment maps to another definition
/// (MG-REQ-1201). The published manifest is read once, before step 1
/// (MG-REQ-0905.5); the store is attached once, and its connection, like every other
/// one of stage 6, is interrupted by the run's cancel token (MG-REQ-0905.4).
///
/// Returns `None` when the run was cancelled: nothing is published then.
///
/// # Errors
///
/// Fails with the error of the step of stage 6 that failed; nothing is published then.
pub fn publish_run(
    ports: &RunPublication<'_>,
    read: &ReadProject,
    plan: &Plan,
    target: &PublishTarget,
) -> Result<Option<Published>, PublishError> {
    let location = target.warehouse.location.display().to_string();
    let catalog = published_in(ports.files, &target.warehouse);
    let own = &target.stores.own.catalog;
    let of_prod = ProdGold::of(ports.prod, &target.stores);
    let previous = Previous::read(&catalog, ports.environment)?
        .map(|previous| placed(previous, ports.prod, (of_prod.as_ref(), own)));
    let manifest = previous.as_ref().map(Previous::manifest);
    let prod = prod_placed(ports.prod, of_prod.as_ref());
    let manifests = (
        (manifest, prod.as_ref()),
        ports.shares_prod,
        of_prod.as_ref(),
    );
    let results = (ports.files, ports.work, ports.named);
    let tables =
        tables::tables(results, read, plan, manifests).map_err(|error| unusable(error.text()))?;
    definitions::check_definitions(&catalog, ports.environment, &tables)?;
    let gold = gold::open(
        ports,
        (&location, &target.stores.own.catalog),
        (&tables, of_prod.as_ref()),
    )?;
    let labels = pii::labels(ports, read, plan, &gold)?;
    let mut adapter = DuckLakeAdapter::on(gold.session.clone(), Arc::clone(&ports.adapter_clock));
    let place = (&catalog, location.as_str(), previous.as_ref());
    let stage = stage(ports, read, place, (&tables, &gold));
    let at = manifest_location(&gold.catalog);
    let mut checks = ProjectChecks::new(ports, read, &tables, &gold, target, &catalog, manifest);
    checks.labels = Some(&labels);
    let fresh = freshness::members(read, ports.extracted, ports.clock.now())?;
    let of_store = (at.as_str(), target.warehouse.encrypted);
    let mut gold_tables = tables.gold(ports.files, of_store, &fresh);
    tables::say_trust(&tables, &mut gold_tables, &read.trust());
    pii::label_tables(&labels, &mut gold_tables, &tables.columns());
    let written = tables.written();
    let of = (read, plan, &written);
    let (intermediate, views) = intermediate::results(ports, of, (&location, &gold))?;
    let results = Results {
        gold: gold_tables,
        intermediate,
        views,
    };
    publish(&stage, &mut adapter, results, &mut checks)
}

/// What each model of `read` promises to who reads its table, by its name (MG-REQ-0668).
fn shapes(read: &ReadProject) -> BTreeMap<String, String> {
    let models = read.models.iter().map(|model| &model.declaration);
    models
        .map(|model| (model.name.clone(), model.shape().to_text()))
        .collect()
}

/// The publication of the run of `read` that `ports` describes, of `tables` into `gold`, whose
/// catalog, location and current manifest are given.
fn stage<'a>(
    ports: &'a RunPublication<'a>,
    read: &ReadProject,
    (catalog, location, previous): (&'a CatalogStore<'a>, &'a str, Option<&'a Previous>),
    (tables, gold): (&'a tables::Tables, &gold::GoldLake),
) -> Stage6<'a> {
    Stage6 {
        catalog,
        environment: ports.environment,
        levels: &tables.levels,
        run_id: ports.run_id,
        mergus_version: ports.mergus_version,
        rollback_window: rollback_window(),
        clock: ports.clock,
        random: ports.random,
        strict_integrity: read.configuration.strict_integrity(),
        lineage: &tables.lineage,
        location,
        previous,
        cancel: ports.cancel,
        witness: ports.witness,
        copied: tables.copied(),
        data_paths: gold.data_paths.clone(),
        reused: tables.reused(),
        base_manifest_id: ports.prod.map(|prod| prod.manifest_id.as_str()),
        source_commit: ports.source_commit,
        names: !ports.shares_prod,
        lease: ports.lease,
        breaches: ports.breaches,
        older: ports.older,
        shapes: shapes(read),
        takes: ports.accepted,
        replaces_others: ports.environment == PROD,
    }
}

/// The fingerprint of each skipped step of `plan` whose result the publication of the run of
/// `read` into `target` reads, to test it and write it in gold: those whose table the current
/// manifest of `environment` does not name with its definition (MG-REQ-1201.5). `prod` and
/// `shares_prod` are those of [`RunPublication`]. Without a manifest that can be
/// read, every skipped gold step: the publication reports why.
#[must_use]
pub fn published_results(
    files: &dyn FileSystem,
    (read, plan): (&ReadProject, &Plan),
    target: &PublishTarget,
    environment: &str,
    (prod, shares_prod): (Option<&MergusManifest>, bool),
) -> BTreeSet<String> {
    let stores = &target.stores;
    let of_prod = ProdGold::of(prod, stores);
    let previous = Previous::read(&published_in(files, &target.warehouse), environment);
    let previous = previous.ok().flatten();
    let previous =
        previous.map(|previous| placed(previous, prod, (of_prod.as_ref(), &stores.own.catalog)));
    let prod = prod_placed(prod, of_prod.as_ref());
    let manifests = (previous.as_ref().map(Previous::manifest), prod.as_ref());
    written_results(read, plan, (manifests, shares_prod, of_prod.as_ref()))
}

/// The fingerprint of each skipped step of `plan` whose result a publication from `start` writes
/// in gold, and so reads.
fn written_results(read: &ReadProject, plan: &Plan, start: tables::Start<'_>) -> BTreeSet<String> {
    let steps = plan.document().steps.iter();
    let skipped: BTreeSet<&str> = steps
        .filter(|step| step.action == StepAction::Skip)
        .map(|step| step.fingerprint.as_str())
        .collect();
    tables::chosen(read, plan, start)
        .into_iter()
        .filter(|chosen| chosen.write && skipped.contains(chosen.table.fingerprint.as_str()))
        .map(|chosen| chosen.table.fingerprint)
        .collect()
}

/// `previous`, the current manifest of the environment that publishes to `own`, whose copies of
/// the manifest `prod` are in the gold `beside`, with the place each gold has today
/// (MG-REQ-0530.2).
fn placed(
    previous: Previous,
    prod: Option<&MergusManifest>,
    (beside, own): (Option<&ProdGold>, &DuckLakeCatalog),
) -> Previous {
    let Some(beside) = beside else {
        return previous;
    };
    previous.with_places(|manifest| beside.place_both(manifest, prod, own))
}

/// The manifest `prod` with the place that `gold`, when it is another gold than the one
/// published to, has today (MG-REQ-0530.2).
fn prod_placed(prod: Option<&MergusManifest>, gold: Option<&ProdGold>) -> Option<MergusManifest> {
    prod.map(|prod| gold.map_or_else(|| prod.clone(), |gold| gold.placed(prod)))
}

/// The rollback window of the environment (MG-REQ-0904).
fn rollback_window() -> Duration {
    DEFAULT_ROLLBACK_WINDOW
}

/// The code of a defect of Mergus (MG-1304).
const INTERNAL: &str = "MG-1304";

/// The code of a candidate that cannot be used (MG-0704).
const CANDIDATE: &str = "MG-0704";

/// The code of a Menura command that cannot run, or whose output Mergus cannot read
/// (MG-REQ-0905.2).
const MENURA: &str = "MG-0207";

/// The failure of a candidate that cannot be used (MG-0704).
fn unusable(error: Text) -> PublishError {
    failed(PublicationStep::Tests, "candidates", CANDIDATE, error)
}

/// The failure of `step` of stage 6, naming `name`, with `code`.
fn failed(step: PublicationStep, name: &str, code: &'static str, message: Text) -> PublishError {
    PublishError::Check {
        step,
        failure: failure(name, code, message),
    }
}

/// A failure of a step of stage 6, naming `name`, with `code`.
fn failure(name: &str, code: &'static str, message: Text) -> StepFailure {
    StepFailure {
        rule: None,
        name: name.to_owned(),
        code: Some(code),
        message,
    }
}
