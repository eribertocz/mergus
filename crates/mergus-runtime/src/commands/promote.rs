//! `mergus promote <env> --to prod [--dry-run] [--yes]` (MG-REQ-1222 to MG-REQ-1225): `prod`
//! points to the current manifest of `<env>` by compare-and-swap when `prod` did not move
//! since that manifest was planned; otherwise `<env>` runs again first, with every gate. It
//! asks the user to confirm before its first change (MG-REQ-1307).

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_cycle::{
    PromoteError, PromotePorts, PromoteProject, Promoted, Promotion, Source, check_commit, promote,
    read_source, source_commit,
};
use mergus_load::store_of;
use mergus_project::{PROD, read_configuration};

use crate::Outcome;
use crate::commands::args::{self, Invocation};
use crate::commands::confirm::{confirm, current_line, refused};
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::halt::Halt;
use crate::commands::metrics;
use crate::commands::name::VERSION;
use crate::commands::output::Output;
use crate::commands::plan::{self, make};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{DRY_RUN, SOURCE_ENV, TARGET_ENV};
use crate::commands::validate::collect;
use crate::commands::{lease, run};
use mergus_contracts::{Diagnostic, Text, Told, text};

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
) -> Result<Ended, CommandError> {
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
            vec![Diagnostic::of_code(UNDECLARED, error.text())],
        ));
    }
    let project = PromoteProject {
        root: &root,
        configuration: &configuration,
    };
    // MG-REQ-0751.4: `prod` never loses the metrics it was published with.
    if let Some(lost) = metrics::lost_by_prod(ports.files, &root, &configuration) {
        return Ok(refused(lost));
    }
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
    output.progress(&replan_notice(&source))?;
    // MG-REQ-1225.2: the run is checked from the working tree before it starts.
    let working = source_commit(ports.git(), &root);
    if let Err(error) = check_commit(ports.git(), &root, working.as_deref(), branch) {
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
) -> Result<Ended, CommandError> {
    let commit = source.manifest().source_commit.as_deref();
    let branch = project.configuration.promotion_branch();
    if let Err(error) = check_commit(ports.git(), project.root, commit, branch) {
        return stopped(&error);
    }
    let dry_run = invocation.flag(DRY_RUN);
    let shown = text!("runtime-instant");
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
) -> Result<Option<Ended>, CommandError> {
    let runs = match replanned(ports, source.environment(), output.run_id()) {
        Ok(runs) => runs,
        Err(halt) => return halt.ending().map(Some),
    };
    let shown = text!("runtime-re-plan", runs);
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
    kind: Text,
) -> Result<Option<Ended>, CommandError> {
    let current = source.prod_id().zip(source.prod_published_at());
    let manifest = source.manifest();
    let lines = vec![
        text!("runtime-environment", name = PROD),
        current_line(current),
        text!(
            "runtime-source",
            environment = source.environment(),
            manifest = &manifest.manifest_id
        ),
        text!("runtime-tables", count = manifest.tables.len()),
        kind,
    ];
    confirm(ports, invocation, output, PROD, lines)
}

/// The count of the steps of the re-plan of `environment` that are not `skip`
/// (MG-REQ-1307.2).
///
/// # Errors
///
/// Halts with what stops planning it, before any change.
fn replanned(ports: &Ports<'_>, environment: &str, run_id: &str) -> Result<usize, Halt> {
    let words = ["plan", "--env", environment].map(str::to_owned);
    let invocation = args::parse(&words).map_err(CommandError::from)?;
    let on_source = ports.on_environment(environment);
    let made = make(&on_source, &invocation, run_id)?;
    let steps = made.planned.plan.document().steps.iter();
    Ok(steps.filter(|step| step.action != StepAction::Skip).count())
}

/// The diagnostics a promotion stopped with before any change.
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the `prod` store cannot be used.
fn stopped(error: &PromoteError) -> Result<Ended, CommandError> {
    match error.code() {
        Some(code) => Ok(refused(Diagnostic::of_code(code, error.text()))),
        None => Err(CommandError::Unreadable(error.text())),
    }
}

/// The instant promotion of `source` (MG-REQ-1223.1): with `dry_run`, what it would do.
fn instant(
    ports: &Ports<'_>,
    project: PromoteProject<'_>,
    source: &Source,
    dry_run: bool,
    output: &mut Output<'_>,
) -> Result<Ended, CommandError> {
    if dry_run {
        let manifest = source.manifest();
        let of_source = manifest.manifest_id.clone();
        output.outcome(moved(source, of_source, None, manifest.tables.len()))?;
        return Ok((exit::SUCCESS, Vec::new()));
    }
    let prod = project
        .configuration
        .for_environment(PROD)
        .map_err(|error| CommandError::Internal(error.text()))?;
    let secrets = ports.cycle().catalog_secrets();
    let store = store_of(&prod, project.root, &secrets, ports.files)
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    let promote_ports = PromotePorts {
        files: ports.files,
        clock: ports.clock,
        random: ports.random,
        database: ports.database,
        store: &store.catalog,
    };
    let run_id = output.run_id().to_owned();
    let promotion = Promotion {
        run_id: &run_id,
        mergus_version: VERSION,
    };
    // MG-REQ-0734.1: the run lock, then the lease of `prod`, before anything changes.
    let holder = ("promote", PROD, run_id.as_str());
    let promoted = lease::under_lease(ports, holder, (project.root, &prod), output, || {
        let of = (project.root, &prod);
        mergus_cycle::move_names(&ports.cycle(), ports.database, of, source.manifest())?;
        Ok::<_, CommandError>(promote(promote_ports, project, source, promotion))
    })?;
    match promoted {
        Ok(promoted) => shown(promoted?, source, output),
        Err(refused) => Ok(self::refused(*refused)),
    }
}

/// What the promotion of `source` ends with, once it is `promoted` or was not.
fn shown(
    promoted: Result<Promoted, PromoteError>,
    source: &Source,
    output: &mut Output<'_>,
) -> Result<Ended, CommandError> {
    let promoted = match promoted {
        Ok(promoted) => promoted,
        Err(error) => return stopped(&error),
    };
    output.published(&promoted.manifest_id)?;
    let (of_source, of_prod) = (promoted.source_manifest_id, promoted.manifest_id);
    output.outcome(moved(source, of_source, Some(of_prod), promoted.tables))?;
    Ok((exit::SUCCESS, Vec::new()))
}

/// `prod` moved to the `tables` tables of the manifest `of_source` of `source`, as its manifest
/// `of_prod`; it did not move with `None`.
fn moved(source: &Source, of_source: String, of_prod: Option<String>, tables: usize) -> Outcome {
    Outcome::Promoted {
        environment: source.environment().to_owned(),
        source_manifest_id: of_source,
        manifest_id: of_prod,
        tables,
    }
}

/// What `promote` says before it runs `source` again (MG-REQ-1222.3).
fn replan_notice(source: &Source) -> Text {
    text!(
        "runtime-prod-moved",
        planned = source
            .manifest()
            .base_manifest_id
            .as_deref()
            .unwrap_or("none"),
        current = source.prod_id().unwrap_or("none"),
        environment = source.environment(),
        manifest = &source.manifest().manifest_id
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
) -> Result<Ended, CommandError> {
    let command = if dry_run { "plan" } else { "run" };
    let words = [command, "--env", environment].map(str::to_owned);
    let invocation = args::parse(&words)?;
    let on_source = ports.on_environment(environment);
    output.set_environment(environment);
    let ran = if dry_run {
        plan::command(&on_source, &invocation, output)
            .map_or_else(Halt::ending, |found| Ok((exit::SUCCESS, found)))
    } else {
        run::command(&on_source, &invocation, output)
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
