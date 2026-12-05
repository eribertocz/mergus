//! Stage 6 of `mergus run` and `mergus backfill` (MG-REQ-0719): the gold models of the plan
//! published from their candidates through [`crate::publish`], with the tests, integrity
//! checks and catalog documents Mergus builds from the project and its Ossie model.

mod candidate;
mod checks;
mod documents;
mod gold;
mod quality;
mod tables;
mod target;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mergus_catalog::{CatalogStore, DEFAULT_ROLLBACK_WINDOW};
use mergus_plan::Plan;
use mergus_ports::{
    CancelToken, Clock, Database, Environment, FileSystem, Process, Random, SqlParser,
};

pub use target::{CLOUD_GOLD, NO_OSSIE_MODEL, PublishTarget, TargetError, publication_target};

use crate::{
    OmittedCheck, PublicationStep, PublishError, Published, ReadProject, Stage6, StepFailure,
    publish,
};
use checks::ProjectChecks;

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
    /// The Mergus version, as in the plan.
    pub mergus_version: &'a str,
    /// The run's scratch directory, where the candidate `catalog_schema` is written for
    /// Menura.
    pub scratch: &'a Path,
}

/// What a publication reported besides its manifest.
#[derive(Debug)]
pub struct RunPublished {
    /// The publication.
    pub published: Published,
    /// The integrity checks that could not run (MG-REQ-0235): each an `MG-0210` warning.
    pub omitted: Vec<OmittedCheck>,
}

/// Runs stage 6 of the run of `read`, whose stage 5 executed `plan` with no failed step,
/// into `target` (MG-REQ-0719).
///
/// # Errors
///
/// Fails with the error of the step of stage 6 that failed; nothing is published then.
pub fn publish_run(
    ports: &RunPublication<'_>,
    read: &ReadProject,
    plan: &Plan,
    target: &PublishTarget,
) -> Result<RunPublished, PublishError> {
    let gold_dir = resolve(&read.root, &target.gold.location);
    let catalog = CatalogStore::local(ports.files, &gold_dir);
    let previous = documents::previous_manifest(&catalog, ports.environment)?;
    let tables = tables::tables(ports.files, read, plan, previous.as_ref())
        .map_err(|error| failed(PublicationStep::Tests, "candidates", &error.to_string()))?;
    let lake = gold::catalog(&read.root, &target.gold)
        .map_err(|message| failed(PublicationStep::Commit, "gold", &message))?;
    ports
        .files
        .create_dir_all(Path::new(&lake.data_path))
        .map_err(|error| failed(PublicationStep::Commit, "gold", &error.to_string()))?;
    let mut adapter = gold::open(ports.database, &lake, Arc::clone(&ports.adapter_clock))?;
    let strict_integrity = read.configuration.strict_integrity();
    let stage = Stage6 {
        catalog: &catalog,
        environment: ports.environment,
        levels: &tables.levels,
        run_id: ports.run_id,
        mergus_version: ports.mergus_version,
        rollback_window: rollback_window(),
        clock: ports.clock,
        random: ports.random,
        strict_integrity,
        lineage: &tables.lineage,
    };
    let mut checks = ProjectChecks::new(
        ports,
        read,
        &tables,
        &lake,
        &target.model,
        &catalog,
        previous,
    );
    let gold_tables = tables.gold(&target.gold);
    let published = publish(&stage, &mut adapter, gold_tables, &mut checks)?;
    Ok(RunPublished {
        published,
        omitted: checks.into_omitted(),
    })
}

/// The rollback window of the environment (MG-REQ-0904).
fn rollback_window() -> Duration {
    DEFAULT_ROLLBACK_WINDOW
}

/// `location` of the project at `root`: as written when absolute, else under `root`.
pub(crate) fn resolve(root: &Path, location: &str) -> PathBuf {
    let path = Path::new(location);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

/// The failure of `step` of stage 6, naming `name`.
fn failed(step: PublicationStep, name: &str, message: &str) -> PublishError {
    PublishError::Check {
        step,
        failure: StepFailure {
            name: name.to_owned(),
            code: None,
            message: message.to_owned(),
        },
    }
}
