//! Stage 6 of `mergus run` and `mergus backfill` (MG-REQ-0719): whether the run publishes,
//! checked before anything is executed, and the publication once stage 5 has no failed step.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_cycle::{
    Executed, MIXED_RUN, ProjectView, Reuse, RunError, judge_results, publication_diagnostics,
    shares_prod_gold, source_commit, stores,
};
use mergus_load::store_of;
use mergus_ops::RawTable;
use mergus_plan::Plan;
use mergus_ports::real::RealClock;
use mergus_ports::{Database, Timestamp};
use mergus_project::{Configuration, ReadProject};
use mergus_publish::{
    PointerLease, PublishTarget, Published, RunPublication, TargetError, publication_target,
    publish_run, store_results, writable,
};

use super::quality::Recorder;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::name::VERSION;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use mergus_contracts::generated::mergus_manifest_v1::OlderInput;
use mergus_contracts::{Diagnostic, Told};

/// How stage 6 ended.
pub(super) enum Stage6 {
    /// The pointer names the manifest `manifest_id`; `warnings` are the checks that could
    /// not run.
    Published {
        manifest_id: String,
        warnings: Vec<Diagnostic>,
    },
    /// The environment has everything of the run already: nothing was written (MG-REQ-0757.4).
    /// `warnings` are the checks that could not run.
    Unchanged { warnings: Vec<Diagnostic> },
    /// Stage 6 failed with these diagnostics; nothing was published.
    Failed(Vec<Diagnostic>),
    /// The run's cancel token stopped stage 6; nothing was published (MG-REQ-0905.4).
    Cancelled,
    /// Stage 6 did not run: the run of an environment other than `prod` both reuses `prod`
    /// entries and computes gold models, which this phase does not publish; this is its
    /// `MG-1205` warning (MG-REQ-1203.5).
    Withheld(Box<Diagnostic>),
}

/// Where the run of `view` publishes: `None` when stage 6 is skipped (MG-REQ-0719.5).
///
/// # Errors
///
/// Halts with the diagnostic of a run that cannot publish, which executes nothing
/// (MG-REQ-0719.4, MG-REQ-0719.6), and when the Ossie model cannot be read.
pub(super) fn target(ports: &Ports<'_>, view: &ProjectView) -> Result<Option<PublishTarget>, Halt> {
    let read = &view.read;
    // MG-REQ-0538.5: refused before its catalog is looked for.
    let stores = match writable(&read.configuration, &read.root) {
        Ok(_) => stores(&ports.cycle(), view)?,
        Err(error) => return Err(refused(&error)),
    };
    publication_target(ports.files, read, stores).map_err(|error| refused(&error))
}

/// The halt of a run that cannot publish because of `error`.
fn refused(error: &TargetError) -> Halt {
    match error {
        TargetError::NoOssieModel { .. } | TargetError::ObjectStore { .. } => {
            let code = error.code().unwrap_or_default();
            Diagnostic::of_code(code, error.text()).into()
        }
        TargetError::Port(_) => CommandError::Unreadable(error.text()).into(),
    }
}

/// What a run gives stage 6 besides its ports.
pub(super) struct RunContext<'a> {
    /// The run.
    pub(super) run_id: &'a str,
    /// The work folder of the project.
    pub(super) work: &'a Path,
    /// The run's scratch directory.
    pub(super) scratch: &'a Path,
    /// The DuckDB of the run, which spills to its scratch directory (MG-REQ-1053.2).
    pub(super) database: &'a dyn Database,
    /// What the run reuses from `prod`, for an environment other than `prod` (MG-REQ-1202.1).
    pub(super) reuse: Option<&'a Reuse<'a>>,
    /// The reason the run forces the schema gate with; `None` when it does not
    /// (MG-REQ-0233).
    pub(super) force_reason: Option<&'a str>,
    /// What the run is built from (MG-REQ-1209).
    pub(super) origin: Origin,
    /// The publisher lease the run holds (MG-REQ-0734); `None` when it takes none.
    pub(super) lease: Option<&'a dyn PointerLease>,
    /// The reason of each table in breach at publication (MG-REQ-0732.2); `None` for none.
    pub(super) breaches: Option<&'a BTreeMap<String, String>>,
    /// The tables of raw whose rows are of an earlier load than the others, by published model
    /// (MG-REQ-0755.3).
    pub(super) older: BTreeMap<String, Vec<OlderInput>>,
    /// The tables whose changes a person accepted (MG-REQ-0668).
    pub(super) accepted: BTreeSet<String>,
    /// The `_extracted_at` of the newest load of each raw table, by this run or an earlier one
    /// of its environment (MG-REQ-0259.1).
    pub(super) extracted: BTreeMap<RawTable, Timestamp>,
    /// The result file of each model the tests name (MG-REQ-0803.4).
    pub(super) named: BTreeMap<String, PathBuf>,
}

/// What a run is built from: whether the gold of its environment is `prod`'s
/// (MG-REQ-1206.2), so that a run that reuses and computes publishes (MG-REQ-1209), and the
/// commit it was built from (MG-REQ-1209.3).
#[derive(Clone, Default)]
pub(super) struct Origin {
    shares_prod: bool,
    source_commit: Option<String>,
}

impl Origin {
    /// What the run of the project at `root`, whose configuration of every environment is
    /// `every`, is built from, found before it plans.
    pub(super) fn of(ports: &Ports<'_>, every: &Configuration, root: &Path) -> Self {
        Self {
            shares_prod: shares_prod_gold(every, ports.env),
            source_commit: source_commit(ports.git(), root),
        }
    }
}

impl<'a> RunContext<'a> {
    /// The context of the run `run_id`, with the work folder and its `scratch` directory, its `database` and,
    /// for an environment other than `prod`, what it reuses from `prod`.
    pub(super) fn new(
        run_id: &'a str,
        (work, scratch): (&'a Path, &'a Path),
        database: &'a dyn Database,
        reuse: Option<&'a Reuse<'a>>,
    ) -> Self {
        Self {
            run_id,
            work,
            scratch,
            database,
            reuse,
            force_reason: None,
            origin: Origin::default(),
            lease: None,
            breaches: None,
            older: BTreeMap::new(),
            accepted: BTreeSet::new(),
            extracted: BTreeMap::new(),
            named: BTreeMap::new(),
        }
    }
}

/// Stage 6 of the run of `read`, after stage 5 ended with `outcome`: run when every step
/// succeeded or was skipped and the run publishes (MG-REQ-0710.3, MG-REQ-0719), `None`
/// otherwise. A run that publishes nothing stores its intermediates all the same (MG-REQ-0531.1). A run of an environment other than `prod` whose gold is not `prod`'s and that
/// both reuses `prod` entries and computes gold models is [`Stage6::Withheld`] instead
/// (MG-REQ-1203.5); one whose gold is `prod`'s publishes (MG-REQ-1209). Any failure is a
/// [`Stage6::Failed`] with its diagnostics, so that the caller still
/// finishes the run cycle and reports the finalizer's warnings with it.
pub(super) fn after_stage5(
    ports: &Ports<'_>,
    run: &RunContext<'_>,
    read: &ReadProject,
    plan: &Plan,
    target: Option<&PublishTarget>,
    outcome: &Result<Executed, RunError>,
    output: &mut Output<'_>,
) -> Option<Stage6> {
    match (outcome, target) {
        (Ok(Executed::Finished { .. }), target) => {
            let withheld = run.reuse.and_then(|reuse| reuse.withheld(ports.env, plan));
            let withheld = withheld.map(|mixed| {
                let warning = Diagnostic::warning_of_code(MIXED_RUN, mixed.message());
                Stage6::Withheld(Box::new(warning))
            });
            let target = target.filter(|_| withheld.is_none());
            stage6(ports, run, (read, plan), target, output).or(withheld)
        }
        _ => None,
    }
}

// size: one literal of what a publication works with
/// Runs stage 6 of `read`, whose stage 5 executed `plan` with no failed step, into `target`, or
/// stores its intermediates alone without one, on the run's DuckDB, reporting its quality outputs on `output` as they end (MG-REQ-0813).
/// Every failure of stage 6 is a [`Stage6::Failed`] diagnostic with its own code
/// (MG-REQ-0905), and `None` when there was only something to store.
fn stage6(
    ports: &Ports<'_>,
    run: &RunContext<'_>,
    (read, plan): (&ReadProject, &Plan),
    target: Option<&PublishTarget>,
    output: &mut Output<'_>,
) -> Option<Stage6> {
    let no_breach = BTreeMap::new();
    let recorder = Recorder::new(&mut *output, run.force_reason);
    let pii_key = ports.cycle().pii_key(read);
    let publication = RunPublication {
        files: ports.files,
        database: run.database,
        parser: ports.sql_parser,
        process: ports.process,
        environment_variables: ports.environment,
        clock: ports.clock,
        // DuckLake reads this clock only to expire snapshots, which a run does not do.
        adapter_clock: Arc::new(RealClock::new()),
        random: ports.random,
        cancel: &ports.cancel,
        run_id: run.run_id,
        environment: ports.env,
        prod: run.reuse.map(Reuse::prod),
        shares_prod: run.origin.shares_prod,
        source_commit: run.origin.source_commit.as_deref(),
        mergus_version: VERSION,
        work: run.work,
        scratch: run.scratch,
        witness: ports.witness,
        quality: &recorder,
        pii_key: pii_key.as_ref(),
        force_schema: recorder.force_schema(),
        lease: run.lease,
        breaches: run.breaches.unwrap_or(&no_breach),
        older: &run.older,
        accepted: &run.accepted,
        extracted: &run.extracted,
        named: &run.named,
        judge: &|judged| {
            judge_results(ports.files, run.work, (run.run_id, run.scratch), judged)
                .map_err(|error| error.text())
        },
    };
    let Some(target) = target else {
        return stored(ports, &publication, (read, plan));
    };
    Some(match publish_run(&publication, read, plan, target) {
        Ok(Some(published)) => moved(&published, output),
        Ok(None) => Stage6::Cancelled,
        Err(error) => Stage6::Failed(publication_diagnostics(&error)),
    })
}

/// Stores the intermediates of `plan`, that the run of `read` computed and does not publish.
fn stored(
    ports: &Ports<'_>,
    publication: &RunPublication<'_>,
    (read, plan): (&ReadProject, &Plan),
) -> Option<Stage6> {
    let cycle = ports.cycle();
    let secrets = cycle.catalog_secrets();
    let store = match store_of(&read.configuration, &read.root, &secrets, ports.files) {
        Ok(store) => store,
        Err(error) => {
            return Some(Stage6::Failed(vec![Diagnostic::from(
                &CommandError::Unreadable(error.text()),
            )]));
        }
    };
    let location = read.configuration.warehouse(&read.root).location;
    let location = location.display().to_string();
    let stored = store_results(publication, (read, plan), (&location, &store.catalog));
    let error = stored.err()?;
    Some(Stage6::Failed(publication_diagnostics(&error)))
}

/// Stage 6 once the pointer moved to the manifest of `published`, or named it already: `published`
/// follows every `quality_result` (MG-REQ-0813.3).
fn moved(published: &Published, output: &mut Output<'_>) -> Stage6 {
    let manifest_id = published.manifest_id.as_str().to_owned();
    let warnings = published
        .omitted
        .iter()
        .map(|omitted| Diagnostic::warning_of_code(omitted.code(), omitted.message()))
        .collect();
    if published.version.is_none() {
        return Stage6::Unchanged { warnings };
    }
    if let Err(error) = output.published(&manifest_id) {
        return Stage6::Failed(vec![Diagnostic::from(&error)]);
    }
    Stage6::Published {
        manifest_id,
        warnings,
    }
}
