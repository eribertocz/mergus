//! `mergus rollback <env> [--dry-run] [--yes]` (MG-REQ-1226): the pointer of `<env>` moves
//! back to its previous manifest by compare-and-swap, once the current one is marked
//! withdrawn and the user confirmed (MG-REQ-1307); with `--json`, one `mergus_rollback`
//! document is printed alone (MG-REQ-0261.1).

use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
use mergus_contracts::{Contract, validate};
use mergus_cycle::{MANIFEST_ELSEWHERE, named_elsewhere};
use mergus_project::read_configuration;
use mergus_upkeep::{RollbackError, RollbackPlan, find_rollback, roll_back};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::confirm::{Stopped, confirm, current_line};
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::lease;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{DRY_RUN, SOURCE_ENV};
use crate::commands::validate::collect;
use mergus_contracts::Diagnostic;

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
) -> Result<Stopped, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let environment = invocation.value(SOURCE_ENV).unwrap_or_default();
    let every = configuration;
    let configuration = match every.for_environment(environment) {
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
    // MG-REQ-0530.5: readers would look for its tables where the store was before it moved.
    let seen = [&configuration, &every];
    if let Some(place) = named_elsewhere(ports.files, &root, seen, plan.manifest_id()) {
        return Ok((exit::SUCCESS, vec![elsewhere(&plan, &place)]));
    }
    let dry_run = invocation.flag(DRY_RUN);
    if !dry_run {
        // MG-REQ-1226.5: the question point, after the checks of MG-REQ-1226.1 and .2.
        if let Some(refused) = confirm(ports, invocation, output, environment, &question(&plan))? {
            return Ok(refused);
        }
        // MG-REQ-0734.1: the run lock, then the lease, before anything changes.
        let run_id = output.run_id().to_owned();
        let holder = ("rollback", environment, run_id.as_str());
        let rolled = lease::under_lease(ports, holder, (&root, &configuration), output, || {
            roll_back(ports.files, ports.clock, (&root, &configuration), &plan)
        })?;
        match rolled {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => return stopped(&error),
            Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
        }
        output.published(plan.manifest_id())?;
    }
    output.outcome(Outcome::Document(document(&plan, dry_run)?))?;
    Ok((exit::SUCCESS, Vec::new()))
}

/// The refusal of the rollback `plan`, whose manifest names its tables in `place`
/// (MG-REQ-0530.5).
fn elsewhere(plan: &RollbackPlan, place: &str) -> Diagnostic {
    let message = format!(
        "the manifest `{}` of `{}` names its tables in `{place}`, where the store was before it \
         was moved; nothing was changed",
        plan.manifest_id(),
        plan.environment()
    );
    Diagnostic::of_code(MANIFEST_ELSEWHERE, message)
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
/// Fails with [`CommandError::Unreadable`] when the store cannot be used.
fn stopped(error: &RollbackError) -> Result<Stopped, CommandError> {
    match error.code() {
        Some(code) => Ok((
            exit::SUCCESS,
            vec![Diagnostic::of_code(code, error.to_string())],
        )),
        None => Err(CommandError::Unreadable(error.to_string())),
    }
}

/// The `mergus_rollback` document of `plan` (MG-REQ-1226.4).
///
/// # Errors
///
/// Fails with [`CommandError::Internal`] when the document does not match its schema.
fn document(
    plan: &RollbackPlan,
    dry_run: bool,
) -> Result<mergus_contracts::ValidDocument, CommandError> {
    let document = MergusRollback {
        contract: MergusRollback::NAME.to_owned(),
        contract_version: i64::from(MergusRollback::VERSION),
        environment: plan.environment().to_owned(),
        withdrawn_manifest_id: plan.withdrawn_manifest_id().to_owned(),
        manifest_id: plan.manifest_id().to_owned(),
        published_at: plan.published_at().to_owned(),
        dry_run,
    };
    validate(&document).map_err(|error| CommandError::Internal(error.to_string()))
}
