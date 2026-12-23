//! Stage 6 of `mergus run` and `mergus backfill` (MG-REQ-0719): whether the run publishes,
//! checked before anything is executed, and the publication once stage 5 has no failed step.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::Plan;
use mergus_ports::real::RealClock;
use mergus_project::Configuration;
use mergus_runtime::{
    Executed, MIXED_RUN, PublishError, PublishTarget, Published, ReadProject, RunError,
    RunPublication, TargetError, mixed_run, publication_target, publish_run, published_results,
    shares_prod_gold, source_commit,
};
use mergus_security::PiiKey;

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::Output;
use crate::quality::Recorder;
use crate::run::Ports;

/// How stage 6 ended.
pub(crate) enum Stage6 {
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

/// Where the run of `read` publishes: `None` when stage 6 is skipped (MG-REQ-0719.5), or
/// the diagnostic of a run that cannot publish, which executes nothing (MG-REQ-0719.4,
/// MG-REQ-0719.6).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the Ossie model cannot be read.
pub(crate) fn target(
    ports: &Ports<'_>,
    read: &ReadProject,
) -> Result<Result<Option<PublishTarget>, Box<Diagnostic>>, CliError> {
    match publication_target(ports.files, read) {
        Ok(target) => Ok(Ok(target)),
        Err(error @ (TargetError::NoOssieModel { .. } | TargetError::CloudGold)) => {
            let code = error.code().unwrap_or_default();
            Ok(Err(Box::new(Diagnostic::of_code(code, error.to_string()))))
        }
        Err(error) => Err(CliError::Unreadable(error.to_string())),
    }
}

/// What a run gives stage 6 besides its ports.
pub(crate) struct RunContext<'a> {
    /// The run.
    pub(crate) run_id: &'a str,
    /// The run's scratch directory.
    pub(crate) scratch: &'a std::path::Path,
    /// The DuckDB of the run, which spills to its scratch directory (MG-REQ-1053.2).
    pub(crate) database: &'a dyn mergus_ports::Database,
    /// The current `prod` manifest, for an environment other than `prod` (MG-REQ-1202.1).
    pub(crate) prod: Option<&'a mergus_contracts::generated::mergus_manifest_v1::MergusManifest>,
    /// The reason the run forces the schema gate with; `None` when it does not
    /// (MG-REQ-0233).
    pub(crate) force_reason: Option<&'a str>,
    /// What the run is built from (MG-REQ-1209).
    pub(crate) origin: Origin,
    /// The publisher lease the run holds (MG-REQ-0734); `None` when it takes none.
    pub(crate) lease: Option<&'a dyn mergus_runtime::PointerLease>,
    /// The reason of each table in breach at publication (MG-REQ-0732.2); `None` for none.
    pub(crate) breaches: Option<&'a std::collections::BTreeMap<String, String>>,
    /// The `_extracted_at` of the newest load of each raw table, by this run or an earlier one
    /// of its environment (MG-REQ-0259.1).
    pub(crate) extracted: std::collections::BTreeMap<mergus_ops::RawTable, mergus_ports::Timestamp>,
}

/// What a run is built from: whether the gold of its environment is `prod`'s
/// (MG-REQ-1206.2), so that a run that reuses and computes publishes (MG-REQ-1209), and the
/// commit it was built from (MG-REQ-1209.3).
#[derive(Default)]
pub(crate) struct Origin {
    pub(crate) shares_prod: bool,
    source_commit: Option<String>,
}

impl Origin {
    /// What the run of the project at `root`, whose configuration of every environment is
    /// `every`, is built from, found before it plans.
    pub(crate) fn of(ports: &Ports<'_>, every: &Configuration, root: &Path) -> Self {
        Self {
            shares_prod: shares_prod_gold(every, ports.env),
            source_commit: source_commit(ports.process, root),
        }
    }
}

impl<'a> RunContext<'a> {
    /// The context of the run `run_id`, with its `scratch` directory, its `database` and,
    /// for an environment other than `prod`, the current `prod` manifest.
    pub(crate) fn new(
        run_id: &'a str,
        scratch: &'a std::path::Path,
        database: &'a dyn mergus_ports::Database,
        prod: Option<&'a mergus_contracts::generated::mergus_manifest_v1::MergusManifest>,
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
            extracted: std::collections::BTreeMap::new(),
        }
    }
}

/// Where a run publishes, and what it starts from.
#[derive(Clone, Copy)]
pub(crate) struct Publishing<'a> {
    /// Its gold; `None` when it publishes nothing.
    pub(crate) target: Option<&'a PublishTarget>,
    /// The current `prod` manifest, for an environment other than `prod`.
    pub(crate) prod: Option<&'a MergusManifest>,
    /// Whether the gold of its environment is `prod`'s (MG-REQ-1206.2).
    pub(crate) shares_prod: bool,
}

impl Publishing<'_> {
    /// Whether stage 6 is withheld for `plan` (MG-REQ-1203.5).
    fn withholds(&self, plan: &Plan) -> bool {
        self.prod.is_some() && !self.shares_prod && mixed_run(plan).is_some()
    }

    /// The fingerprint of each result kept in work that stage 6 of `plan` reads
    /// (MG-REQ-0707.1).
    pub(crate) fn reads(
        &self,
        ports: &Ports<'_>,
        read: &ReadProject,
        plan: &Plan,
    ) -> BTreeSet<String> {
        match self.target {
            Some(target) if !self.withholds(plan) => {
                let start = (self.prod, self.shares_prod);
                published_results(ports.files, (read, plan), target, ports.env, start)
            }
            _ => BTreeSet::new(),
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
pub(crate) fn after_stage5(
    ports: &Ports<'_>,
    run: &RunContext<'_>,
    read: &ReadProject,
    plan: &Plan,
    target: Option<&PublishTarget>,
    outcome: &Result<Executed, RunError>,
    output: &mut Output<'_>,
) -> Option<Stage6> {
    let publishing = Publishing {
        target,
        prod: run.prod,
        shares_prod: run.origin.shares_prod,
    };
    match (outcome, target) {
        (Ok(Executed::Finished { .. }), _) if publishing.withholds(plan) => {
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
    let no_breach = std::collections::BTreeMap::new();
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
        mergus_version: env!("CARGO_PKG_VERSION"),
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
        return Stage6::Failed(vec![Diagnostic::of_cli(&error)]);
    }
    Stage6::Published {
        manifest_id,
        warnings: published
            .omitted
            .iter()
            .map(|omitted| warning(omitted.code(), omitted.message()))
            .collect(),
    }
}

/// The key of the pseudonyms of a sampled `pii` value (MG-REQ-0815.4), resolved only when a
/// source of `read` has `[pii]` decisions, which every `pii` label comes from; `None` when it
/// does not resolve.
fn pii_key(ports: &Ports<'_>, read: &ReadProject) -> Option<PiiKey> {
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

/// A warning diagnostic of `code`.
fn warning(code: &'static str, message: String) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(code, message);
    diagnostic.warning = true;
    diagnostic
}

/// What a finished run prints for a person: the manifest it published, or that it published
/// nothing (MG-REQ-0710.3, MG-REQ-0719.3).
pub(crate) fn summary(plan: &Plan, manifest: Option<&str>) -> String {
    let steps = &plan.document().steps;
    let computed = steps
        .iter()
        .filter(|step| step.action == StepAction::Compute)
        .count();
    let mut text = String::new();
    // Writing to a `String` cannot fail.
    let skipped = steps.len() - computed;
    let _ = match manifest {
        Some(manifest) => writeln!(
            text,
            "run: {computed} computed, {skipped} skipped; published the manifest {manifest}"
        ),
        None => writeln!(
            text,
            "run: {computed} computed, {skipped} skipped; nothing was published, the results stay as candidates in work"
        ),
    };
    text
}
