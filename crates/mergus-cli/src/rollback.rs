//! `mergus rollback <env> [--dry-run] [--yes]` (MG-REQ-1226): the pointer of `<env>` moves
//! back to its previous manifest by compare-and-swap, once the current one is marked
//! withdrawn and the user confirmed (MG-REQ-1307); with `--json`, one `mergus_rollback`
//! document is printed alone (MG-REQ-0261.1).

use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
use mergus_contracts::{Contract, validate};
use mergus_project::read_configuration;
use mergus_runtime::{PointerLease, RollbackError, RollbackPlan, find_rollback, roll_back};

use crate::args::Invocation;
use crate::commands::{DRY_RUN, SOURCE_ENV};
use crate::confirm::{Stopped, confirm, current_line};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::execution::lease;
use crate::exit;
use crate::output::Output;
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// Runs `rollback` for `invocation` and returns its exit code and the diagnostics it stopped
/// with, whose codes give the rest of its exit code.
///
/// # Errors
///
/// Fails when the project cannot be found or read, its gold cannot be used, or the output
/// cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Stopped, CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let environment = invocation.value(SOURCE_ENV).unwrap_or_default();
    let configuration = match configuration.for_environment(environment) {
        Ok(configuration) => configuration,
        Err(error) => {
            let diagnostic = Diagnostic::of_code(UNDECLARED, error.to_string());
            return Ok((exit::SUCCESS, vec![diagnostic]));
        }
    };
    output.set_environment(environment);
    let now = ports.clock.now();
    let plan = match find_rollback(ports.files, &root, &configuration, environment, now) {
        Ok(plan) => plan,
        Err(error) => return stopped(&error),
    };
    let dry_run = invocation.flag(DRY_RUN);
    if !dry_run {
        // MG-REQ-1226.5: the question point, after the checks of MG-REQ-1226.1 and .2.
        if let Some(refused) = confirm(ports, invocation, output, environment, &question(&plan))? {
            return Ok(refused);
        }
        // MG-REQ-0734.1: the run lock, then the lease, before anything changes.
        let run_id = output.run_id().to_owned();
        let holder = ("rollback", environment, run_id.as_str());
        let (lock, held) = match lease::lock_and_take(ports, holder, &root, &configuration)? {
            Ok(taken) => taken,
            Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
        };
        let rolled = match held.as_ref().map(PointerLease::renew_before_move) {
            Some(Err(error)) => Err(error),
            _ => Ok(roll_back(
                ports.files,
                ports.clock,
                (&root, &configuration),
                &plan,
            )),
        };
        let warnings = lease::release(held);
        drop(lock);
        match rolled {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => return stopped(&error),
            Err(error) => return Ok((exit::SUCCESS, vec![lease::diagnostic(&error)?])),
        }
        output.published(plan.manifest_id())?;
        if !warnings.is_empty() {
            return finish(output, &plan, dry_run, warnings);
        }
    }
    finish(output, &plan, dry_run, Vec::new())
}

/// Prints what the rollback did, or would do, and ends with `warnings`.
fn finish(
    output: &mut Output<'_>,
    plan: &RollbackPlan,
    dry_run: bool,
    warnings: Vec<Diagnostic>,
) -> Result<Stopped, CliError> {
    if output.json() {
        output.hold_document(&document(plan, dry_run)?);
    } else {
        output.report(&summary(plan, dry_run))?;
    }
    Ok((exit::SUCCESS, warnings))
}

/// What a rollback shows before it asks (MG-REQ-1307.2): the environment, its current
/// manifest and the manifest it moves back to.
fn question(plan: &RollbackPlan) -> [String; 3] {
    [
        format!("Environment: {}", plan.environment()),
        current_line(Some((
            plan.withdrawn_manifest_id(),
            plan.withdrawn_published_at(),
        ))),
        format!(
            "Back to: {} (published {})",
            plan.manifest_id(),
            plan.published_at()
        ),
    ]
}

/// The diagnostics a rollback stopped with.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the store cannot be used.
fn stopped(error: &RollbackError) -> Result<Stopped, CliError> {
    match error.code() {
        Some(code) => Ok((
            exit::SUCCESS,
            vec![Diagnostic::of_code(code, error.to_string())],
        )),
        None => Err(CliError::Unreadable(error.to_string())),
    }
}

/// The `mergus_rollback` document of `plan` (MG-REQ-1226.4).
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when the document does not match its schema.
fn document(
    plan: &RollbackPlan,
    dry_run: bool,
) -> Result<mergus_contracts::ValidDocument, CliError> {
    let document = MergusRollback {
        contract: MergusRollback::NAME.to_owned(),
        contract_version: i64::from(MergusRollback::VERSION),
        environment: plan.environment().to_owned(),
        withdrawn_manifest_id: plan.withdrawn_manifest_id().to_owned(),
        manifest_id: plan.manifest_id().to_owned(),
        published_at: plan.published_at().to_owned(),
        dry_run,
    };
    validate(&document).map_err(|error| CliError::Internal(error.to_string()))
}

/// What a rollback prints for a person: the withdrawn and the current manifest and when the
/// current one was published (MG-REQ-1226.4); with `--dry-run`, what it would do.
fn summary(plan: &RollbackPlan, dry_run: bool) -> String {
    let (environment, withdrawn, current, published_at) = (
        plan.environment(),
        plan.withdrawn_manifest_id(),
        plan.manifest_id(),
        plan.published_at(),
    );
    if dry_run {
        format!(
            "rollback: `{environment}` would withdraw the manifest {withdrawn} and point to the \
             manifest {current}, published at {published_at}; nothing was changed\n"
        )
    } else {
        format!(
            "rollback: `{environment}` withdrew the manifest {withdrawn} and points to the \
             manifest {current}, published at {published_at}\n"
        )
    }
}
