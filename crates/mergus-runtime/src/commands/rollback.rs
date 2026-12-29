//! `mergus rollback <env> [--dry-run] [--yes]` (MG-REQ-1226): the pointer of `<env>` moves
//! back to its previous manifest by compare-and-swap, once the current one is marked
//! withdrawn and the user confirmed (MG-REQ-1307); with `--json`, one `mergus_rollback`
//! document is printed alone (MG-REQ-0261.1).

use std::path::Path;

use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
use mergus_cycle::{MANIFEST_ELSEWHERE, named_elsewhere, shares_prod_gold};
use mergus_load::store_of;
use mergus_project::{Configuration, PROD, read_configuration};
use mergus_upkeep::{RollbackError, RollbackPlan, find_rollback, roll_back};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::confirm::{Stopped, confirm, current_line, refused};
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::lease;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{DRY_RUN, SOURCE_ENV};
use crate::commands::validate::collect;
use mergus_contracts::{Contract, Diagnostic, Text, Told, text, validate};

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
    let Some(every) = collect(read_configuration(ports.files, &root), &mut diagnostics)? else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let environment = invocation.value(SOURCE_ENV).unwrap_or_default();
    let configuration = match every.for_environment(environment) {
        Ok(configuration) => configuration,
        Err(error) => return Ok(refused(Diagnostic::of_code(UNDECLARED, error.text()))),
    };
    output.set_environment(environment);
    let now = ports.clock.now();
    let plan = match find_rollback(ports.files, &root, &configuration, environment, now) {
        Ok(plan) => plan,
        Err(error) => return stopped(&error),
    };
    if let Some(misplaced) = elsewhere(ports, &root, (&configuration, &every), &plan) {
        return Ok(refused(misplaced));
    }
    let dry_run = invocation.flag(DRY_RUN);
    if !dry_run {
        // MG-REQ-1226.5: the question point, after the checks of MG-REQ-1226.1 and .2.
        if let Some(stopped) = confirm(ports, invocation, output, environment, question(&plan))? {
            return Ok(stopped);
        }
        let of = (root.as_path(), &configuration, &every);
        if let Some(stopped) = moved_back(ports, of, environment, &plan, output)? {
            return Ok(stopped);
        }
        output.published(plan.manifest_id())?;
    }
    output.outcome(Outcome::Document(document(&plan, dry_run)?))?;
    Ok((exit::SUCCESS, Vec::new()))
}

/// Does `plan` for `environment` of the project at `root`, whose configuration is `seen` and that of
/// every environment `every`, under the run lock, then the lease, taken before anything changes
/// (MG-REQ-0734.1); what stopped it, if anything did.
fn moved_back(
    ports: &Ports<'_>,
    (root, seen, every): (&Path, &Configuration, &Configuration),
    environment: &str,
    plan: &RollbackPlan,
    output: &mut Output<'_>,
) -> Result<Option<Stopped>, CommandError> {
    let run_id = output.run_id().to_owned();
    let holder = ("rollback", environment, run_id.as_str());
    let rolled = lease::under_lease(ports, holder, (root, seen), output, || {
        // An environment that shares the store of `prod` leaves the names of `prod`.
        if !shares_prod_gold(every, environment) {
            mergus_cycle::move_names(
                &ports.cycle(),
                ports.database,
                (root, seen),
                plan.manifest(),
            )?;
        }
        Ok::<_, CommandError>(roll_back(ports.files, ports.clock, (root, seen), plan))
    })?;
    match rolled {
        Ok(rolled) => match rolled? {
            Ok(_) => Ok(None),
            Err(error) => stopped(&error).map(Some),
        },
        Err(diagnostic) => Ok(Some(refused(*diagnostic))),
    }
}

/// The refusal of the rollback `plan` of the project at `root` when its manifest names its tables
/// where the store was before it moved: readers would look for them there (MG-REQ-0530.5).
/// `seen` is the configuration of its environment, and `every` that of the whole project.
fn elsewhere(
    ports: &Ports<'_>,
    root: &Path,
    (seen, every): (&Configuration, &Configuration),
    plan: &RollbackPlan,
) -> Option<Diagnostic> {
    let cycle = ports.cycle();
    let secrets = cycle.catalog_secrets();
    // A store whose secret has no value is not compared: nothing says where it is.
    let prod = every.for_environment(PROD).ok();
    let here: Vec<_> = std::iter::once(seen)
        .chain(prod.as_ref())
        .map(|of| store_of(of, root, &secrets, ports.files).map(|store| store.catalog))
        .collect::<Result<_, _>>()
        .ok()?;
    let place = named_elsewhere(ports.files, (root, seen), &here, plan.manifest_id())?;
    let message = text!(
        "runtime-elsewhere",
        manifest = plan.manifest_id(),
        environment = plan.environment(),
        place
    );
    Some(Diagnostic::of_code(MANIFEST_ELSEWHERE, message))
}

/// What a rollback shows before it asks (MG-REQ-1307.2): the environment, its current
/// manifest and the manifest it moves back to.
fn question(plan: &RollbackPlan) -> Vec<Text> {
    vec![
        text!("runtime-environment", name = plan.environment()),
        current_line(Some((
            plan.withdrawn_manifest_id(),
            plan.withdrawn_published_at(),
        ))),
        text!(
            "runtime-back-to",
            manifest = plan.manifest_id(),
            published_at = plan.published_at()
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
        Some(code) => Ok(refused(Diagnostic::of_code(code, error.text()))),
        None => Err(CommandError::Unreadable(error.text())),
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
    validate(&document).map_err(|error| CommandError::Internal(error.text()))
}
