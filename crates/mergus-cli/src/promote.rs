//! `mergus promote <env> --to prod [--dry-run] [--yes]` (MG-REQ-1222 to MG-REQ-1225): `prod`
//! points to the current manifest of `<env>` by compare-and-swap when `prod` did not move
//! since that manifest was planned; otherwise `<env>` runs again first, with every gate. It
//! asks the user to confirm before its first change (MG-REQ-1307).

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_project::{PROD, read_configuration};
use mergus_runtime::{
    PointerLease, PromoteError, PromotePorts, PromoteProject, Promoted, Promotion, Source,
    check_commit, promote, read_source, source_commit,
};

use crate::args::{self, Invocation};
use crate::commands::{DRY_RUN, SOURCE_ENV, TARGET_ENV};
use crate::confirm::{confirm, current_line};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::execution::{self, lease};
use crate::exit;
use crate::output::Output;
use crate::planning::{make, plan};
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// What a promotion stops with: its exit code and diagnostics.
type Ended = (u8, Vec<Diagnostic>);

/// Runs `promote` for `invocation` and returns its exit code and diagnostics.
///
/// # Errors
///
/// Fails when the project cannot be found or read, or the output cannot be written.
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
    if let Err(error) = configuration.for_environment(environment) {
        return Ok((
            exit::SUCCESS,
            vec![Diagnostic::of_code(UNDECLARED, error.to_string())],
        ));
    }
    let project = PromoteProject {
        root: &root,
        configuration: &configuration,
    };
    let source = match invocation.value(TARGET_ENV) {
        Some(PROD) => read_source(ports.files, project, environment),
        _ => Err(not_prod_store(environment)),
    };
    let source = match source {
        Ok(source) => source,
        Err(error) => return stopped(&error),
    };
    let branch = configuration.promotion_branch();
    let dry_run = invocation.flag(DRY_RUN);
    if source.instant() {
        return checked_instant(ports, invocation, output, project, &source);
    }
    output.report(&replan_notice(&source))?;
    // MG-REQ-1225.2: the run is checked from the working tree before it starts.
    let working = source_commit(ports.process, &root);
    if let Err(error) = check_commit(ports.process, &root, working.as_deref(), branch) {
        return stopped(&error);
    }
    if !dry_run && let Some(refused) = ask_replan(ports, invocation, output, &source)? {
        return Ok(refused);
    }
    replan(ports, project, environment, dry_run, output)
}

/// The instant promotion of `source` once its commit is on the promotion branch
/// (MG-REQ-1225.2) and the user confirmed it (MG-REQ-1307).
fn checked_instant(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
    project: PromoteProject<'_>,
    source: &Source,
) -> Result<Ended, CliError> {
    let commit = source.manifest().source_commit.as_deref();
    let branch = project.configuration.promotion_branch();
    if let Err(error) = check_commit(ports.process, project.root, commit, branch) {
        return stopped(&error);
    }
    let dry_run = invocation.flag(DRY_RUN);
    let shown = "Instant: prod did not move".to_owned();
    if !dry_run && let Some(refused) = ask(ports, invocation, output, source, shown)? {
        return Ok(refused);
    }
    instant(ports, project, source, dry_run, output)
}

/// The refusal of a promotion to an environment other than `prod` (MG-REQ-1222.1).
fn not_prod_store(environment: &str) -> PromoteError {
    PromoteError::NotProdStore {
        environment: environment.to_owned(),
    }
}

/// Asks to confirm a promotion that runs `source` again first, naming how many models the
/// re-plan runs (MG-REQ-1307.2); a plan that cannot be made stops it before any change.
fn ask_replan(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
    source: &Source,
) -> Result<Option<Ended>, CliError> {
    let runs = match replanned(ports, source.environment())? {
        Ok(runs) => runs,
        Err(diagnostics) => return Ok(Some((exit::SUCCESS, diagnostics))),
    };
    let shown = format!("Re-plan: {runs} models run before publication");
    ask(ports, invocation, output, source, shown)
}

/// Asks, at the question point, to confirm the promotion of `source` (MG-REQ-1307.2): the
/// environment `prod` and its current manifest, the source and the count of its tables, then
/// `kind`, which says whether the promotion is instant or re-plans.
fn ask(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
    source: &Source,
    kind: String,
) -> Result<Option<Ended>, CliError> {
    let current = source.prod_id().zip(source.prod_published_at());
    let manifest = source.manifest();
    let lines = [
        format!("Environment: {PROD}"),
        current_line(current),
        format!("Source: {} {}", source.environment(), manifest.manifest_id),
        format!("Tables: {}", manifest.tables.len()),
        kind,
    ];
    confirm(ports, invocation, output, PROD, &lines)
}

/// The count of the steps of the re-plan of `environment` that are not `skip`
/// (MG-REQ-1307.2), or the diagnostics that stop planning it, before any change.
///
/// # Errors
///
/// Fails when the plan cannot be made.
fn replanned(
    ports: &Ports<'_>,
    environment: &str,
) -> Result<Result<usize, Vec<Diagnostic>>, CliError> {
    let words = ["plan", "--env", environment].map(str::to_owned);
    let invocation = args::parse(&words)?;
    let on_source = ports.on_environment(environment);
    Ok(make(&on_source, &invocation)?.map(|made| {
        made.plan
            .document()
            .steps
            .iter()
            .filter(|step| step.action != StepAction::Skip)
            .count()
    }))
}

/// The diagnostics a promotion stopped with before any change.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the `prod` store cannot be used.
fn stopped(error: &PromoteError) -> Result<Ended, CliError> {
    match error.code() {
        Some(code) => Ok((
            exit::SUCCESS,
            vec![Diagnostic::of_code(code, error.to_string())],
        )),
        None => Err(CliError::Unreadable(error.to_string())),
    }
}

/// The instant promotion of `source` (MG-REQ-1223.1): with `dry_run`, what it would do.
fn instant(
    ports: &Ports<'_>,
    project: PromoteProject<'_>,
    source: &Source,
    dry_run: bool,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    if dry_run {
        let manifest = source.manifest();
        output.report(&format!(
            "promote: `prod` would point to the {} tables of the `{}` manifest {}; nothing was changed\n",
            manifest.tables.len(),
            source.environment(),
            manifest.manifest_id
        ))?;
        return Ok((exit::SUCCESS, Vec::new()));
    }
    let promote_ports = PromotePorts {
        files: ports.files,
        clock: ports.clock,
        random: ports.random,
    };
    let run_id = output.run_id().to_owned();
    let promotion = Promotion {
        run_id: &run_id,
        mergus_version: env!("CARGO_PKG_VERSION"),
    };
    // MG-REQ-0734.1: the run lock, then the lease of `prod`, before anything changes.
    let holder = ("promote", PROD, run_id.as_str());
    let prod = project
        .configuration
        .for_environment(PROD)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    let (lock, held) = match lease::lock_and_take(ports, holder, project.root, &prod)? {
        Ok(taken) => taken,
        Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
    };
    let promoted = match held.as_ref().map(PointerLease::renew_before_move) {
        Some(Err(error)) => Err(error),
        _ => Ok(promote(promote_ports, project, source, promotion)),
    };
    let mut warnings = lease::release(held);
    drop(lock);
    match promoted {
        Ok(Ok(promoted)) => {
            output.published(&promoted.manifest_id)?;
            output.report(&summary(source.environment(), &promoted))?;
            Ok((exit::SUCCESS, warnings))
        }
        Ok(Err(error)) => stopped(&error).map(|(code, mut found)| {
            found.append(&mut warnings);
            (code, found)
        }),
        Err(error) => Ok((exit::SUCCESS, vec![lease::diagnostic(&error)?])),
    }
}

/// What `promote` says before it runs `source` again (MG-REQ-1222.3).
fn replan_notice(source: &Source) -> String {
    format!(
        "promote: `prod` moved from {} to {} since the `{}` manifest {} was planned; `{}` runs \
         again, with every gate, then its new manifest is promoted\n",
        source
            .manifest()
            .base_manifest_id
            .as_deref()
            .unwrap_or("none"),
        source.prod_id().unwrap_or("none"),
        source.environment(),
        source.manifest().manifest_id,
        source.environment()
    )
}

/// Runs `environment` again, as `mergus run --env <environment>` does, then promotes the
/// manifest it published (MG-REQ-1222.3); with `dry_run`, prints that plan instead.
fn replan(
    ports: &Ports<'_>,
    project: PromoteProject<'_>,
    environment: &str,
    dry_run: bool,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    let command = if dry_run { "plan" } else { "run" };
    let words = [command, "--env", environment].map(str::to_owned);
    let invocation = args::parse(&words)?;
    let on_source = ports.on_environment(environment);
    output.set_environment(environment);
    let ran = if dry_run {
        plan(&on_source, &invocation, output).map(|diagnostics| (exit::SUCCESS, diagnostics))
    } else {
        execution::run(&on_source, &invocation, output)
    };
    output.set_environment(PROD);
    let (code, diagnostics) = ran?;
    let failed = diagnostics.iter().any(|diagnostic| !diagnostic.warning);
    if dry_run || code != exit::SUCCESS || failed {
        return Ok((code, diagnostics));
    }
    let source = match read_source(ports.files, project, environment) {
        Ok(source) => source,
        Err(error) => return stopped(&error),
    };
    let (code, mut more) = instant(ports, project, &source, false, output)?;
    let mut all = diagnostics;
    all.append(&mut more);
    Ok((code, all))
}

/// What a promotion prints for a person: the source and new `prod` manifests and the count
/// of tables it points to (MG-REQ-1222.4).
fn summary(environment: &str, promoted: &Promoted) -> String {
    format!(
        "promote: the `{environment}` manifest {} is now the `prod` manifest {}, pointing to {} tables\n",
        promoted.source_manifest_id, promoted.manifest_id, promoted.tables
    )
}
