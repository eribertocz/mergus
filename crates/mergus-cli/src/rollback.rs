//! `mergus rollback <env> [--dry-run]` (MG-REQ-1226): the pointer of `<env>` moves back to
//! its previous manifest by compare-and-swap, once the current one is marked withdrawn; with
//! `--json`, one `mergus_rollback` document is printed alone (MG-REQ-0261.1).

use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
use mergus_contracts::{Contract, validate};
use mergus_project::read_configuration;
use mergus_runtime::{RollbackError, RollbackPlan, find_rollback, roll_back};

use crate::args::Invocation;
use crate::commands::{DRY_RUN, SOURCE_ENV};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::exit;
use crate::output::Output;
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// What a rollback ends with: its exit code and diagnostics.
type Ended = (u8, Vec<Diagnostic>);

/// Runs `rollback` for `invocation` and returns its exit code and diagnostics.
///
/// # Errors
///
/// Fails when the project cannot be found or read, its gold cannot be used, or the output
/// cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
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
        if let Err(error) = roll_back(ports.files, ports.clock, (&root, &configuration), &plan) {
            return stopped(&error);
        }
        output.published(plan.manifest_id())?;
    }
    if output.json() {
        output.hold_document(&document(&plan, dry_run)?);
    } else {
        output.report(&summary(&plan, dry_run))?;
    }
    Ok((exit::SUCCESS, Vec::new()))
}

/// The diagnostics a rollback stopped with.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the store cannot be used.
fn stopped(error: &RollbackError) -> Result<Ended, CliError> {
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
