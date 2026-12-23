//! `mergus run [<selection>]` and `mergus backfill <model> --from <date> [--to <date>]`
//! (MG-REQ-0710): stages 1 to 4 as `plan` does them, then stage 5 into candidates in work,
//! through the run cycle of `mergus-cycle`, then stage 6 when every step succeeded or was
//! skipped (MG-REQ-0710.3, MG-REQ-0719).

use std::collections::BTreeSet;
use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{Run, RunError, Shared, sharing};
use mergus_engine_polars::child_environment;
use mergus_plan::PlanRequest;
use mergus_ports::{Database, Python};
use mergus_project::{Configuration, ReadProject, RunParameters};
use mergus_publish::{Held, PublishTarget, scratch_dir};

pub(crate) mod check;
mod extracted;
mod finish;
pub(crate) mod found;
pub(crate) mod gates;
pub(crate) mod lease;
mod lineage;
mod request;
pub(crate) mod reuse;
pub(crate) mod stages;
pub(crate) mod stored;
mod tested;
pub(crate) mod upstream;

use finish::ended;
use reuse::{Reuse, prod_of};
use stages::{Asked, Staged, stages};
use tested::Publishing;

use crate::args::Invocation;
use crate::diagnostic::Diagnostic;
use crate::environment;
use crate::error::CliError;
use crate::exit;
use crate::freshness;
use crate::limits;
use crate::models::{self, Opened, Project};
use crate::output::Output;
use crate::publication::{self, Origin, RunContext};
use crate::python;
use crate::run::Ports;
use crate::work::Context;

/// Runs stages 1 to 5 for `invocation` and returns the exit code the run itself ends with,
/// 7 when cancelled, with its diagnostics. An error in stages 1 to 4 executes nothing
/// (MG-REQ-0710.1). The commit the run is built from is found before it plans
/// (MG-REQ-1209.3).
///
/// # Errors
///
/// Fails when the project cannot be found or read, an argument is invalid, no DuckDB is
/// available, or the run cannot be reported.
pub(crate) fn run(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let Stage1 {
        project,
        read,
        asked,
        request,
        python,
        database,
        target,
        every,
        prod,
    } = match stage1(ports, invocation, output.run_id()) {
        Ok(Ok(stage1)) => stage1,
        Ok(Err(diagnostics)) => return Ok((exit::SUCCESS, diagnostics)),
        Err(_) if ports.cancel.is_cancelled() => return Ok((exit::CANCELLED, Vec::new())),
        Err(error) => return Err(error),
    };
    let reuse = prod.as_ref().map(|prod| Reuse::new(prod, &read, &every));
    let mut cycle = match begin(ports, invocation, &project.root, &read, output.run_id()) {
        Ok(cycle) => cycle,
        Err(error) => return Ok((exit::SUCCESS, vec![of_run(&error)?])),
    };
    // MG-REQ-1102.6: the finalizer removes the scratch directory and the run lock after the
    // journal load, the report and the lease; the run keeps its lock until then.
    output.keep_zone(cycle.hand_over());
    // MG-REQ-0734.1: the lease is taken after the run lock and before anything is extracted
    // or changed.
    let gold = target.as_ref().map(|target| target.gold.location.as_str());
    let held = match lease::take(ports, invocation, &project.root, gold, output.run_id())? {
        Ok(held) => held,
        Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
    };
    let begun = Begun {
        whole: (&project, &read, &asked),
        every: &every,
        request: &request,
        python: python.as_deref(),
        reuse: reuse.as_ref(),
        origin: Origin::of(ports, &every, &project.root),
        target: target.as_ref(),
        prod: prod.as_ref(),
        held,
        gold,
    };
    execute(ports, invocation, (begun, cycle, database), output).map(|ended| warned(ended, &read))
}

/// `ended` with the warnings of the files of `read`: the Python functions applied to rows never
/// fail the run (MG-REQ-0689).
fn warned(ended: (u8, Vec<Diagnostic>), read: &ReadProject) -> (u8, Vec<Diagnostic>) {
    let (code, mut diagnostics) = ended;
    diagnostics.extend(read.warnings.iter().map(Diagnostic::of_warning));
    (code, diagnostics)
}

/// What a run has once its run lock and its lease are taken.
struct Begun<'s> {
    whole: Asked<'s>,
    /// The configuration of every environment, as `project.toml` declares it.
    every: &'s Configuration,
    request: &'s PlanRequest,
    python: Option<&'s dyn Python>,
    reuse: Option<&'s Reuse<'s>>,
    origin: Origin,
    target: Option<&'s PublishTarget>,
    prod: Option<&'s MergusManifest>,
    held: Option<Held<'s>>,
    gold: Option<&'s str>,
}

/// The database of `shared`, for what runs beside no model, and `cycle` with its models sharing
/// the machine (MG-REQ-0716); both as they are without one.
pub(crate) fn with_share<'s>(
    shared: Option<&'s Shared>,
    database: &'s dyn Database,
    cycle: Run<'s>,
) -> (&'s dyn Database, Run<'s>) {
    match shared {
        Some(shared) => (
            shared.database.as_ref(),
            cycle.with_resources(shared.resources),
        ),
        None => (database, cycle),
    }
}

/// Stages 2 to 6 of `begun` in its run cycle `cycle`, under its lease renewed every 30
/// seconds (MG-REQ-0734.3), with DuckDB spilling into the run's private
/// scratch directory, removed with it (MG-REQ-1053.2). The tables in breach at publication are
/// `stale` (MG-REQ-0259.3, MG-REQ-0732.2).
fn execute<'s>(
    ports: &'s Ports<'_>,
    invocation: &Invocation,
    (begun, cycle, database): (Begun<'s>, Run<'s>, &'s dyn Database),
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let spilling = database.spilling_to(cycle.scratch());
    let database = spilling.as_deref().unwrap_or(database);
    let shared = sharing(database).map_err(CliError::Port)?;
    let (database, cycle) = with_share(shared.as_ref(), database, cycle);
    let context = Context {
        ports,
        database,
        python: begun.python,
        scratch: cycle.scratch().to_path_buf(),
        parameters: parameters(begun.request),
    };
    let (stage, held) = ((&context, &cycle, begun.reuse), begun.held.as_ref());
    let renewed = lease::renewing(held, || {
        let publishing = Publishing::new(begun.target, &begun.origin, begun.prod);
        let request = (begun.request, publishing);
        let ran = match stages(stage, begun.whole, request, output)? {
            Staged::Refused(diagnostics) => return Ok(Err(diagnostics)),
            Staged::Ran(ran) => *ran,
        };
        let (run_id, read) = (output.run_id().to_owned(), begun.whole.1);
        let mut run = RunContext::new(&run_id, cycle.scratch(), database, begun.prod);
        run.force_reason = crate::force_schema::reason(invocation);
        run.origin = begun.origin;
        run.lease = held.map(|held| held as &dyn mergus_publish::PointerLease);
        let facts = freshness::facts(ports, (&read.root, begun.every), &ran.loads);
        let breaches = freshness::breaches(ports, read, &facts);
        run.breaches = Some(&breaches);
        run.extracted = facts.last_checked;
        run.named = ran.named;
        let (plan, outcome) = (&ran.plan, &ran.outcome);
        let stage6 =
            publication::after_stage5(ports, &run, read, plan, begun.target, outcome, output);
        Ok::<_, CliError>(Ok((ran.plan, ran.outcome, stage6, ran.warned)))
    })?;
    // MG-REQ-1102.6: the finalizer removes the lease after the journal load and the report.
    if let (Some(held), Some(gold)) = (begun.held, begun.gold) {
        output.keep_lease((begun.whole.0.root.clone(), gold.to_owned()), held.detach());
    }
    let (plan, outcome, stage6, warned) = match renewed {
        Ok(ran) => ran,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    ended(&cycle.finish(outcome), &plan, (stage6, warned), output)
}

/// Begins the run `run_id` of `read`, at `root`, with its limits (MG-REQ-0718) and the
/// `wall_time` of its models (MG-REQ-0739.2).
fn begin<'a>(
    ports: &'a Ports<'_>,
    invocation: &Invocation,
    root: &'a Path,
    read: &ReadProject,
    run_id: &str,
) -> Result<Run<'a>, RunError> {
    Run::begin_with_limits(
        ports.files,
        root,
        run_id,
        ports.cancel.clone(),
        limits::of(invocation, limits::of_project(&read.configuration)),
        ports.clock,
    )
    .map(|run| {
        let models = read.models.iter().map(|model| model.options.name.clone());
        run.with_models(models.collect())
            .with_model_wall_times(mergus_cycle::model_wall_times(read))
    })
}

/// The Python of the Polars steps, opened once for the run `run_id` of `project` when it
/// has a `.py` model: the configured one, or the managed environment, created now when it is
/// missing (MG-REQ-0681.1). Its children get only the allowlisted environment, with the run's
/// scratch directory as their temporary directory (MG-REQ-0636.1).
///
/// # Errors
///
/// Fails with [`CliError::Python`] when no Python can run the steps, or when Ctrl-C ended the
/// creation of the environment, which ends the run as cancelled (MG-REQ-0710.2).
pub(crate) fn interpreter(
    ports: &Ports<'_>,
    project: &Project,
    run_id: &str,
) -> Result<Option<Box<dyn Python>>, CliError> {
    if !project
        .models
        .iter()
        .any(|model| model.path().ends_with(".py"))
    {
        return Ok(None);
    }
    let scratch = scratch_dir(&project.root, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    python::ready(ports, &project.root, env).map(Some)
}

/// What stage 1 gives a run.
struct Stage1<'p> {
    project: Project,
    /// The read project, as the selected environment sees it.
    read: ReadProject,
    /// The models its selection names.
    asked: BTreeSet<String>,
    request: PlanRequest,
    /// The Python of its Polars steps, `None` without a `.py` model.
    python: Option<Box<dyn Python>>,
    database: &'p dyn Database,
    /// Where the run publishes; `None` when it does not.
    target: Option<PublishTarget>,
    /// The configuration of every environment.
    every: Configuration,
    /// The current `prod` manifest an environment other than `prod` reuses.
    prod: Option<MergusManifest>,
}

/// Stage 1 of the run `run_id` of `invocation`: its project and its request, seen from the
/// environment of `ports` (MG-REQ-1206.2), and where the run publishes, refused before anything
/// is executed when it cannot (MG-REQ-0719.4, .6). For an environment other than `prod`, the
/// request reuses the current `prod` manifest (MG-REQ-1203.1).
fn stage1<'p>(
    ports: &'p Ports<'_>,
    invocation: &Invocation,
    run_id: &str,
) -> Result<Result<Stage1<'p>, Vec<Diagnostic>>, CliError> {
    let asked = |project: &Project, read: &ReadProject| {
        let request = request::request(ports, invocation, project, read)?;
        let database = ports.database.ok_or(CliError::NoDatabase)?;
        Ok::<_, CliError>(request.map(|(asked, request)| (asked, request, database)))
    };
    let Opened {
        project,
        mut read,
        python,
        asked: (asked, mut request, database),
    } = match models::open(ports, run_id, asked)? {
        Ok(opened) => opened,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let every = read.configuration.clone();
    read.configuration = environment::seen(ports, &read.root, &every)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    let target = match publication::target(ports, &read)? {
        Ok(target) => target,
        Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
    };
    let prod = match prod_of(ports, &read, &every, &mut request) {
        Ok(prod) => prod,
        Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
    };
    Ok(Ok(Stage1 {
        project,
        read,
        asked,
        request,
        python,
        database,
        target,
        every,
        prod,
    }))
}

/// The diagnostic of a failed run cycle; an error without a code is a defect of Mergus.
pub(crate) fn of_run(error: &RunError) -> Result<Diagnostic, CliError> {
    error
        .code()
        .map(|code| Diagnostic::of_code(code, error.to_string()))
        .ok_or_else(|| CliError::Internal(error.to_string()))
}

/// 0001-01-01T00:00:00Z, the first instant a `TIMESTAMPTZ` of a Polars step can have: the
/// `period_start` of a model computed whole (MG-REQ-0652.6).
const FIRST_INSTANT: i64 = -62_135_596_800_000_000;

/// 9999-12-31T23:59:59.999999Z, the last one: the `period_end` of a model computed whole
/// (MG-REQ-0652.6).
const LAST_INSTANT: i64 = 253_402_300_799_999_999;

/// The run parameters: `run_time` is the instant the run of `request` starts and `run_date`
/// its day, both in UTC (MG-REQ-0603). A run computes every incremental model whole, so its
/// period is every instant (MG-REQ-0652.6).
pub(crate) fn parameters(request: &PlanRequest) -> RunParameters {
    RunParameters {
        run_date: request.run_date(),
        run_time: request.run_time(),
        period_start: FIRST_INSTANT,
        period_end: LAST_INSTANT,
    }
}

#[cfg(test)]
mod tests {
    use mergus_plan::Instant;

    use super::*;

    #[test]
    fn mg_req_0603_the_run_parameters_are_the_start_of_the_run() {
        let mut request = PlanRequest::new("0.5.0", "staging", BTreeSet::new());
        request.run_start = Instant::from_unix_seconds(20_809 * 86_400 + 3_723);
        let values = parameters(&request);
        assert_eq!(values.run_date, 20_809);
        assert_eq!(values.run_time, (20_809 * 86_400 + 3_723) * 1_000_000);
    }
}
