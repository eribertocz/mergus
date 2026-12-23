//! Stage 6 of `mergus run` and `mergus backfill` (MG-REQ-0719): whether the run publishes,
//! checked before anything is executed, and the publication once stage 5 has no failed step.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{Executed, MIXED_RUN, RunError, mixed_run, shares_prod_gold, source_commit};
use mergus_ops::RawTable;
use mergus_plan::Plan;
use mergus_ports::real::RealClock;
use mergus_ports::{Database, Timestamp};
use mergus_project::{Configuration, ReadProject};
use mergus_publish::{
    PointerLease, PublishError, PublishTarget, Published, RunPublication, TargetError,
    publication_target, publish_run,
};
use mergus_security::PiiKey;

use super::quality::Recorder;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::name::VERSION;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use mergus_contracts::Diagnostic;

/// How stage 6 ended.
pub(super) enum Stage6 {
    /// The pointer names the manifest `manifest_id`; `warnings` are the checks that could
    /// not run.
    Published {
        manifest_id: String,
        warnings: Vec<Diagnostic>,
    },
    /// Stage 6 failed with these diagnostics; nothing was published.
    Failed(Vec<Diagnostic>),
    /// The run's cancel token stopped stage 6; nothing was published (MG-REQ-0905.4).
    Cancelled,
    /// Stage 6 did not run: the run of an environment other than `prod` both reuses `prod`
    /// entries and computes gold models, which this phase does not publish; this is its
    /// `MG-1205` warning (MG-REQ-1203.5).
    Withheld(Box<Diagnostic>),
}

/// Where the run of `read` publishes: `None` when stage 6 is skipped (MG-REQ-0719.5).
///
/// # Errors
///
/// Halts with the diagnostic of a run that cannot publish, which executes nothing
/// (MG-REQ-0719.4, MG-REQ-0719.6), and when the Ossie model cannot be read.
pub(super) fn target(ports: &Ports<'_>, read: &ReadProject) -> Result<Option<PublishTarget>, Halt> {
    publication_target(ports.files, read).map_err(|error| match error {
        TargetError::NoOssieModel { .. } | TargetError::CloudGold => {
            let code = error.code().unwrap_or_default();
            Diagnostic::of_code(code, error.to_string()).into()
        }
        error => CommandError::Unreadable(error.to_string()).into(),
    })
}

/// What a run gives stage 6 besides its ports.
pub(super) struct RunContext<'a> {
    /// The run.
    pub(super) run_id: &'a str,
    /// The run's scratch directory.
    pub(super) scratch: &'a Path,
    /// The DuckDB of the run, which spills to its scratch directory (MG-REQ-1053.2).
    pub(super) database: &'a dyn Database,
    /// The current `prod` manifest, for an environment other than `prod` (MG-REQ-1202.1).
    pub(super) prod: Option<&'a MergusManifest>,
    /// The reason the run forces the schema gate with; `None` when it does not
    /// (MG-REQ-0233).
    pub(super) force_reason: Option<&'a str>,
    /// What the run is built from (MG-REQ-1209).
    pub(super) origin: Origin,
    /// The publisher lease the run holds (MG-REQ-0734); `None` when it takes none.
    pub(super) lease: Option<&'a dyn PointerLease>,
    /// The reason of each table in breach at publication (MG-REQ-0732.2); `None` for none.
    pub(super) breaches: Option<&'a BTreeMap<String, String>>,
    /// The `_extracted_at` of the newest load of each raw table, by this run or an earlier one
    /// of its environment (MG-REQ-0259.1).
    pub(super) extracted: BTreeMap<RawTable, Timestamp>,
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
            source_commit: source_commit(ports.process, root),
        }
    }
}

impl<'a> RunContext<'a> {
    /// The context of the run `run_id`, with its `scratch` directory, its `database` and,
    /// for an environment other than `prod`, the current `prod` manifest.
    pub(super) fn new(
        run_id: &'a str,
        scratch: &'a Path,
        database: &'a dyn Database,
        prod: Option<&'a MergusManifest>,
    ) -> Self {
        Self {
            run_id,
            scratch,
            database,
            prod,
            force_reason: None,
            origin: Origin::default(),
            lease: None,
            breaches: None,
            extracted: BTreeMap::new(),
        }
    }
}

/// Stage 6 of the run of `read`, after stage 5 ended with `outcome`: run when every step
/// succeeded or was skipped and the run publishes (MG-REQ-0710.3, MG-REQ-0719), `None`
/// otherwise. A run of an environment other than `prod` whose gold is not `prod`'s and that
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
        (Ok(Executed::Finished { .. }), _)
            if run.prod.is_some() && !run.origin.shares_prod && mixed_run(plan).is_some() =>
        {
            let message = mixed_run(plan)
                .map(|mixed| mixed.message())
                .unwrap_or_default();
            let warning = Diagnostic::warning_of_code(MIXED_RUN, message);
            Some(Stage6::Withheld(Box::new(warning)))
        }
        (Ok(Executed::Finished { .. }), Some(target)) => {
            Some(publish(ports, run, (read, plan), target, output))
        }
        _ => None,
    }
}

/// Runs stage 6 of `read`, whose stage 5 executed `plan` with no failed step, into `target`
/// on the run's DuckDB, reporting its quality outputs on `output` as they end (MG-REQ-0813).
/// Every failure of stage 6 is a [`Stage6::Failed`] diagnostic with its own code
/// (MG-REQ-0905).
fn publish(
    ports: &Ports<'_>,
    run: &RunContext<'_>,
    (read, plan): (&ReadProject, &Plan),
    target: &PublishTarget,
    output: &mut Output<'_>,
) -> Stage6 {
    let no_breach = BTreeMap::new();
    let recorder = Recorder::new(&mut *output, run.force_reason);
    let pii_key = pii_key(ports, read);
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
        prod: run.prod,
        shares_prod: run.origin.shares_prod,
        source_commit: run.origin.source_commit.as_deref(),
        mergus_version: VERSION,
        scratch: run.scratch,
        witness: ports.witness,
        quality: &recorder,
        pii_key: pii_key.as_ref(),
        force_schema: recorder.force_schema(),
        lease: run.lease,
        breaches: run.breaches.unwrap_or(&no_breach),
        extracted: &run.extracted,
    };
    match publish_run(&publication, read, plan, target) {
        Ok(Some(published)) => moved(&published, output),
        Ok(None) => Stage6::Cancelled,
        Err(error) => Stage6::Failed(failed(&error)),
    }
}

/// Stage 6 once the pointer moved to the manifest of `published`: `published` follows every
/// `quality_result` (MG-REQ-0813.3).
fn moved(published: &Published, output: &mut Output<'_>) -> Stage6 {
    let manifest_id = published.manifest_id.as_str().to_owned();
    if let Err(error) = output.published(&manifest_id) {
        return Stage6::Failed(vec![Diagnostic::from(&error)]);
    }
    Stage6::Published {
        manifest_id,
        warnings: published
            .omitted
            .iter()
            .map(|omitted| Diagnostic::warning_of_code(omitted.code(), omitted.message()))
            .collect(),
    }
}

/// The key of the pseudonyms of a sampled `pii` value (MG-REQ-0815.4), resolved only when a
/// source of `read` has `[pii]` decisions, which every `pii` label comes from; `None` when it
/// does not resolve.
pub(crate) fn pii_key(ports: &Ports<'_>, read: &ReadProject) -> Option<PiiKey> {
    let labelled = read
        .configuration
        .sources
        .iter()
        .any(|source| source.file.value.get("pii").is_some());
    labelled
        .then(|| mergus_security::pii_key(ports.env, ports.environment, ports.keychain).ok())
        .flatten()
}

/// The diagnostics of a failed stage 6: one per error of a blocked schema gate
/// (MG-REQ-0232.1), else one with the error's code (MG-REQ-0905).
fn failed(error: &PublishError) -> Vec<Diagnostic> {
    if let PublishError::SchemaGate(errors) = error {
        return errors
            .iter()
            .map(|error| Diagnostic::of_code(error.code, error.to_string()))
            .collect();
    }
    vec![Diagnostic::of_code(error.code(), error.to_string())]
}
