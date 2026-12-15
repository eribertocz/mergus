//! `mergus promote <env> --to prod [--dry-run]` (MG-REQ-1222 to MG-REQ-1225): `prod` points
//! to the current manifest of `<env>` by compare-and-swap when `prod` did not move since that
//! manifest was planned; otherwise `<env>` runs again first, with every gate.

use mergus_project::{PROD, read_configuration};
use mergus_runtime::{
    PromoteError, PromotePorts, PromoteProject, Promoted, Promotion, Source, check_commit, promote,
    read_source, source_commit,
};

use crate::args::{self, Invocation};
use crate::commands::{DRY_RUN, SOURCE_ENV, TARGET_ENV};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::execution;
use crate::exit;
use crate::output::Output;
use crate::planning::plan;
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
        let diagnostic = Diagnostic::of_code(UNDECLARED, error.to_string());
        return Ok((exit::SUCCESS, vec![diagnostic]));
    }
    let project = PromoteProject {
        root: &root,
        configuration: &configuration,
    };
    let source = match invocation.value(TARGET_ENV) {
        Some(PROD) => read_source(ports.files, project, environment),
        _ => Err(PromoteError::NotProdStore {
            environment: environment.to_owned(),
        }),
    };
    let source = match source {
        Ok(source) => source,
        Err(error) => return stopped(&error),
    };
    let branch = configuration.promotion_branch();
    let dry_run = invocation.flag(DRY_RUN);
    if source.instant() {
        let commit = source.manifest().source_commit.as_deref();
        if let Err(error) = check_commit(ports.process, &root, commit, branch) {
            return stopped(&error);
        }
        return instant(ports, project, &source, dry_run, output);
    }
    output.report(&replan_notice(&source))?;
    // MG-REQ-1225.2: the run is checked from the working tree before it starts.
    let working = source_commit(ports.process, &root);
    if let Err(error) = check_commit(ports.process, &root, working.as_deref(), branch) {
        return stopped(&error);
    }
    replan(ports, project, environment, dry_run, output)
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
    match promote(promote_ports, project, source, promotion) {
        Ok(promoted) => {
            output.published(&promoted.manifest_id)?;
            output.report(&summary(source.environment(), &promoted))?;
            Ok((exit::SUCCESS, Vec::new()))
        }
        Err(error) => stopped(&error),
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
