//! Stage 6 of `mergus run` and `mergus backfill` (MG-REQ-0719): whether the run publishes,
//! checked before anything is executed, and the publication once stage 5 has no failed step.

use std::fmt::Write as _;
use std::sync::Arc;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::Plan;
use mergus_ports::real::RealClock;
use mergus_runtime::{
    Executed, PublishError, PublishTarget, ReadProject, RunError, RunPublication, TargetError,
    publication_target, publish_run,
};

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::ENVIRONMENT;
use crate::run::Ports;

/// How stage 6 ended.
pub(crate) enum Stage6 {
    /// The pointer names the manifest `manifest_id`; `warnings` are the checks that could
    /// not run and the evidence withdrawn.
    Published {
        manifest_id: String,
        warnings: Vec<Diagnostic>,
    },
    /// Stage 6 failed with these diagnostics; nothing was published.
    Failed(Vec<Diagnostic>),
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
}

/// Stage 6 of the run of `read`, after stage 5 ended with `outcome`: run when every step
/// succeeded or was skipped and the run publishes (MG-REQ-0710.3, MG-REQ-0719), `None`
/// otherwise. Any failure is a [`Stage6::Failed`] with its diagnostics, so that the caller still
/// finishes the run cycle and reports the finalizer's warnings with it.
pub(crate) fn after_stage5(
    ports: &Ports<'_>,
    run: &RunContext<'_>,
    read: &ReadProject,
    plan: &Plan,
    target: Option<&PublishTarget>,
    outcome: &Result<Executed, RunError>,
) -> Option<Stage6> {
    match (outcome, target) {
        (Ok(Executed::Finished { .. }), Some(target)) => Some(
            publish(ports, run, read, plan, target)
                .unwrap_or_else(|error| Stage6::Failed(vec![Diagnostic::of_cli(&error)])),
        ),
        _ => None,
    }
}

/// Runs stage 6 of `read`, whose stage 5 executed `plan` with no failed step, into `target`.
///
/// # Errors
///
/// Fails with [`CliError::NoDatabase`] without DuckDB, and with [`CliError::Internal`] for
/// a failure of stage 6 without a code.
fn publish(
    ports: &Ports<'_>,
    run: &RunContext<'_>,
    read: &ReadProject,
    plan: &Plan,
    target: &PublishTarget,
) -> Result<Stage6, CliError> {
    let database = ports.database.ok_or(CliError::NoDatabase)?;
    let publication = RunPublication {
        files: ports.files,
        database,
        parser: ports.sql_parser,
        process: ports.process,
        environment_variables: ports.environment,
        clock: ports.clock,
        // The DuckLake adapter reads its clock only to expire snapshots, which a run does
        // not do.
        adapter_clock: Arc::new(RealClock::new()),
        random: ports.random,
        cancel: &ports.cancel,
        run_id: run.run_id,
        environment: ENVIRONMENT,
        mergus_version: env!("CARGO_PKG_VERSION"),
        scratch: run.scratch,
    };
    match publish_run(&publication, read, plan, target) {
        Ok(published) => {
            let mut warnings: Vec<Diagnostic> = published
                .omitted
                .iter()
                .map(|omitted| warning(omitted.code(), omitted.message()))
                .collect();
            warnings.extend(
                published
                    .published
                    .warnings
                    .iter()
                    .map(|missing| warning(missing.code(), missing.message())),
            );
            Ok(Stage6::Published {
                manifest_id: published.published.manifest_id.as_str().to_owned(),
                warnings,
            })
        }
        Err(error) => failed(&error).map(Stage6::Failed),
    }
}

/// The diagnostics of a failed stage 6: one per error of a blocked schema gate
/// (MG-REQ-0232.1), else one; an error without a code is a defect of Mergus.
fn failed(error: &PublishError) -> Result<Vec<Diagnostic>, CliError> {
    if let PublishError::SchemaGate(errors) = error {
        return Ok(errors
            .iter()
            .map(|error| Diagnostic::of_code(error.code, error.to_string()))
            .collect());
    }
    error
        .code()
        .map(|code| vec![Diagnostic::of_code(code, error.to_string())])
        .ok_or_else(|| CliError::Internal(error.to_string()))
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
