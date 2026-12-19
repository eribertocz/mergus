//! `mergus run [<selection>]` and `mergus backfill <model> --from <date> [--to <date>]`
//! (MG-REQ-0710): stages 1 to 4 as `plan` does them, then stage 5 into candidates in work,
//! through the run cycle of `mergus-runtime`, then stage 6 when every step succeeded or was
//! skipped (MG-REQ-0710.3, MG-REQ-0719).

use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::{CANCELLED, NO_GOLD, OpsSettings};
use mergus_plan::{Instant, Plan, PlanError, PlanRequest};
use mergus_ports::{Database, PortError, Python};
use mergus_project::{Configuration, RunParameters};
use mergus_runtime::{
    Executed, PublishTarget, ReadError, ReadPorts, ReadProject, Run, RunError, RunReport,
    child_environment, plan_project, read_project, scratch_dir,
};

pub(crate) mod gates;
pub(crate) mod lease;
mod request;
mod reuse;

use reuse::{Reuse, adopt, prod_of};

use crate::args::Invocation;
use crate::detector;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::exit;
use crate::freshness;
use crate::inputs::run_inputs;
use crate::limits;
use crate::models::{self, Project};
use crate::numbering::lines;
use crate::output::Output;
use crate::pii;
use crate::planning::{refresh_diagnostics, steps};
use crate::publication::{self, Origin, RunContext, Stage6};
use crate::run::Ports;
use crate::run_report;
use crate::step_events::{Events, engines};
use crate::work::{Context, work};

const SECONDS_PER_DAY: i64 = 86_400;

/// The code of a project whose Python cannot run its Polars steps (MG-REQ-0617.4).
const NO_PYTHON: &str = "MG-0629";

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
    let project = match models::read(ports)? {
        Ok(project) => project,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    let mut request = request::request(ports, invocation, &project)?;
    let database = ports.database.ok_or(CliError::NoDatabase)?;
    let python = match interpreter(ports, &project, output.run_id())? {
        Ok(python) => python,
        Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
    };
    let root = (project.root.as_path(), &mut request);
    let (read, target, every, prod) = match read_stage(ports, database, python.as_deref(), root)? {
        Ok(read) => read,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    let reuse = prod.as_ref().map(|prod| Reuse::new(prod, &read, &every));
    let origin = Origin::of(ports, &every, &project.root);
    let cycle = match begin(ports, invocation, &project.root, &read, output.run_id()) {
        Ok(cycle) => cycle,
        Err(error) => return Ok((exit::SUCCESS, vec![of_run(&error)?])),
    };
    // MG-REQ-0734.1: the lease after the run lock, before anything is extracted or changed;
    // dropped before `cycle`, so it is removed before the run lock is released.
    let gold = target.as_ref().map(|target| target.gold.location.as_str());
    let held = match lease::take(ports, invocation, &project.root, gold, output.run_id())? {
        Ok(held) => held,
        Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
    };
    // MG-REQ-1053.2: DuckDB spills into the run's private scratch directory, removed with it.
    let spilling = database.spilling_to(cycle.scratch());
    let database = spilling.as_deref().unwrap_or(database);
    let context = Context {
        ports,
        database,
        python: python.as_deref(),
        scratch: cycle.scratch().to_path_buf(),
        parameters: parameters(&request),
    };
    // A run that ends before stage 5 is finalized when `cycle` is dropped (MG-REQ-0709.1).
    let stage = (&context, &cycle, reuse.as_ref());
    let renewed = lease::renewing(held.as_ref(), || {
        let (plan, outcome, warned, loads) = match stages(stage, &project, &read, &request, output)?
        {
            Staged::Refused(diagnostics) => return Ok(Err(diagnostics)),
            Staged::Ran(plan, outcome, warned, loads) => (plan, outcome, warned, loads),
        };
        // MG-REQ-0259.3 and MG-REQ-0732.2: the tables in breach at publication are `stale`.
        let settings = OpsSettings::of_project(&read.root, Some(&read.configuration.project.value));
        let breaches = freshness::breaches(ports, &read, &settings, &loads);
        let run_id = output.run_id().to_owned();
        let mut run = RunContext::new(&run_id, cycle.scratch(), database, prod.as_ref());
        run.force_reason = crate::force_schema::reason(invocation);
        run.origin = origin;
        run.lease = held
            .as_ref()
            .map(|held| held as &dyn mergus_runtime::PointerLease);
        run.breaches = Some(&breaches);
        let stage6 =
            publication::after_stage5(ports, &run, &read, &plan, target.as_ref(), &outcome, output);
        Ok(Ok((plan, outcome, stage6, warned)))
    })?;
    let (plan, outcome, stage6, warned) = match renewed {
        Ok(ran) => ran,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    // MG-REQ-1102.6: the finalizer removes the lease, then the scratch directory and the run
    // lock.
    let released = lease::release(held);
    let mut ended = ended(&cycle.finish(outcome), &plan, (stage6, warned), output)?;
    ended.1.extend(released);
    Ok(ended)
}

/// Begins the run `run_id` of `read`, at `root`, with its limits (MG-REQ-0718).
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
}

/// The exit code and the diagnostics of the run `report` of `plan`, ended by `stage6` when
/// it ran, after its human summary, which names the manifest published (MG-REQ-0719.3); the
/// finalizer's failures are warnings after the run's own error (MG-REQ-0709.2), and after them
/// the warnings `held` of the columns the PII detector held (MG-REQ-0406.2) and of very late
/// rows (MG-REQ-0420.2). Why nothing was published goes to the run report (MG-REQ-1106.2).
fn ended(
    report: &RunReport,
    plan: &Plan,
    (stage6, held): (Option<Stage6>, Vec<Diagnostic>),
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let (code, mut diagnostics) = match (&report.outcome, stage6) {
        (Ok(Executed::Finished { .. }), None) => {
            output.planned(|planned| planned.not_published = Some(NO_GOLD.to_owned()));
            output.report(&publication::summary(plan, None))?;
            (exit::SUCCESS, Vec::new())
        }
        (Ok(Executed::Finished { .. }), Some(Stage6::Withheld(warning))) => {
            output.planned(|planned| planned.not_published = Some(warning.code.to_owned()));
            output.report(&publication::summary(plan, None))?;
            (exit::SUCCESS, vec![*warning])
        }
        (
            Ok(Executed::Finished { .. }),
            Some(Stage6::Published {
                manifest_id,
                warnings,
            }),
        ) => {
            output.report(&publication::summary(plan, Some(&manifest_id)))?;
            (exit::SUCCESS, warnings)
        }
        (Ok(_), Some(Stage6::Failed(diagnostics))) => {
            let code = diagnostics.first().map(|first| first.code.to_owned());
            output.planned(|planned| planned.not_published = code);
            (exit::SUCCESS, diagnostics)
        }
        (Ok(Executed::Cancelled), _) | (Ok(_), Some(Stage6::Cancelled)) => {
            output.planned(|planned| planned.not_published = Some(CANCELLED.to_owned()));
            output.report("run cancelled; nothing was published\n")?;
            (exit::CANCELLED, Vec::new())
        }
        (Err(error), _) => (exit::SUCCESS, vec![of_run(error)?]),
    };
    for error in &report.warnings {
        let mut warning = of_run(error)?;
        warning.warning = true;
        diagnostics.push(warning);
    }
    diagnostics.extend(held);
    Ok((code, diagnostics))
}

/// The `ops.loads` rows of the loads of a run.
type Loads = Vec<serde_json::Map<String, serde_json::Value>>;

/// How stages 2 to 5 ended.
enum Staged {
    /// Stages 2 to 4 refused the run, with these diagnostics; nothing was executed.
    Refused(Vec<Diagnostic>),
    /// Stage 5 ran the plan, with this outcome, the warnings of the columns the PII detector
    /// held (MG-REQ-0406.2) and of very late rows (MG-REQ-0420.2), and the `ops.loads` rows of
    /// its loads (MG-REQ-1102.2).
    Ran(
        Box<Plan>,
        Result<Executed, RunError>,
        Vec<Diagnostic>,
        Loads,
    ),
}

/// The context of stages 2 to 5: the run's work context, its cycle, which the caller
/// finishes, and what it reuses from `prod`.
type StageContext<'s, 'a> = (&'s Context<'a>, &'s Run<'a>, Option<&'s Reuse<'s>>);

/// Stages 2 to 5 inside the run cycle of `stage`, which the caller finishes. In an
/// environment other than `prod`, a plan that would write a table of the current `prod`
/// manifest stops before stage 5 (MG-REQ-1202.2), and each reused model that a computed
/// step reads is read pinned from `prod` (MG-REQ-1203.2).
fn stages(
    (context, cycle, reuse): StageContext<'_, '_>,
    project: &Project,
    read: &ReadProject,
    request: &PlanRequest,
    output: &mut Output<'_>,
) -> Result<Staged, CliError> {
    let plan = match plan(project, read, request, cycle, output)? {
        Ok(plan) => plan,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    if let Some(diagnostic) = reuse.and_then(|reuse| reuse.shared_write(&plan)) {
        return Ok(Staged::Refused(vec![diagnostic]));
    }
    let pii = match pii::of_read(context.ports.sql_parser, read)? {
        Ok(pii) => pii,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let cleared = match gates::gates(read, &pii, output)? {
        Ok(cleared) => cleared,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let inputs = match run_inputs(context, read, &plan)? {
        Ok(inputs) => inputs,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let (mut work, numbered) = match work(context, read, &plan, &inputs)? {
        Ok(work) => work,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let adopted = match adopt(context, cycle, reuse, &plan)? {
        Ok(adopted) => adopted,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    output.plan_ready(steps(&plan))?;
    output.report(&lines(&numbered))?;
    let engines = engines(read);
    let mut events = Events::new(output, &engines);
    let outcome = cycle.execute_with_events(&adopted, &cleared, &mut work, &mut events);
    events.end()?;
    // MG-REQ-1102.2: one `load` line per load registry row the run committed.
    let loads = inputs.committed_loads();
    if let Some(ops) = output.ops() {
        for row in &loads {
            ops.row(mergus_ops::LineKind::Load, row.clone())?;
        }
    }
    let (lines, late) = detector::loads(&inputs.reported());
    output.report(&lines)?;
    let (passed, mut held) = detector::report(&inputs.detected());
    output.report(&passed)?;
    held.extend(late);
    Ok(Staged::Ran(Box::new(plan), outcome, held, loads))
}

/// Stage 3: the plan of `request`, kept for the run report (MG-REQ-1106.3), or the
/// diagnostics of a refresh that cannot be planned.
fn plan(
    project: &Project,
    read: &ReadProject,
    request: &PlanRequest,
    cycle: &Run<'_>,
    output: &mut Output<'_>,
) -> Result<Result<Plan, Vec<Diagnostic>>, CliError> {
    match plan_project(read, request, cycle.available()) {
        Ok(plan) => {
            run_report::keep_plan(output, &plan);
            if let Some(ops) = output.ops() {
                ops.keep_models(&plan, read);
            }
            Ok(Ok(plan))
        }
        Err(PlanError::Refresh(errors)) => Ok(Err(refresh_diagnostics(project, &errors))),
        Err(error) => Err(CliError::Internal(error.to_string())),
    }
}

/// The Python of a run, `None` without a `.py` model, or the diagnostic of none found.
type Located = Result<Option<Box<dyn Python>>, Box<Diagnostic>>;

/// The Python of the Polars steps, located once for the run `run_id` of `project` when it
/// has a `.py` model. Its children get only the allowlisted environment, with the run's
/// scratch directory as their temporary directory (MG-REQ-0636.1).
///
/// Returns the `MG-0629` diagnostic when no interpreter is found (MG-REQ-0617.4).
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when locating it fails otherwise.
fn interpreter(ports: &Ports<'_>, project: &Project, run_id: &str) -> Result<Located, CliError> {
    if !project
        .models
        .iter()
        .any(|model| model.path().ends_with(".py"))
    {
        return Ok(Ok(None));
    }
    let scratch = scratch_dir(&project.root, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    match ports.python.locate(&project.root, env) {
        Ok(python) => Ok(Ok(Some(python))),
        Err(error @ PortError::PythonNotFound { .. }) => Ok(Err(Box::new(Diagnostic::of_code(
            NO_PYTHON,
            format!(
                "{error}; set `[python] interpreter` or create the project's `.venv` with polars"
            ),
        )))),
        Err(error) => Err(CliError::Internal(error.to_string())),
    }
}

/// The read project, as the selected environment sees it, where its run publishes, `None`
/// when it does not, the configuration of every environment, and the current `prod`
/// manifest an environment other than `prod` reuses.
type Stage1 = (
    ReadProject,
    Option<PublishTarget>,
    Configuration,
    Option<MergusManifest>,
);

/// Stage 1 through the runtime, every error at once (MG-REQ-0702), of the project at `root`,
/// seen from the environment of `ports` (MG-REQ-1206.2), and where the run publishes, refused
/// before anything is executed when it cannot (MG-REQ-0719.4, .6). For an environment other
/// than `prod`, `request` reuses the current `prod` manifest (MG-REQ-1203.1).
fn read_stage(
    ports: &Ports<'_>,
    database: &dyn Database,
    python: Option<&dyn Python>,
    (root, request): (&Path, &mut PlanRequest),
) -> Result<Result<Stage1, Vec<Diagnostic>>, CliError> {
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python,
        database: Some(database),
    };
    match read_project(&read_ports, root) {
        Ok(mut read) => {
            let original = read.configuration.clone();
            read.configuration = original
                .for_environment(ports.env)
                .map_err(|error| CliError::Internal(error.to_string()))?;
            let target = match publication::target(ports, &read)? {
                Ok(target) => target,
                Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
            };
            Ok(prod_of(ports, &read, &original, request)
                .map(|prod| (read, target, original, prod))
                .map_err(|diagnostic| vec![*diagnostic]))
        }
        Err(ReadError::Invalid(files)) => Ok(Err(files
            .iter()
            .flat_map(|file| file.errors.iter().map(Diagnostic::of_project))
            .collect())),
        Err(ReadError::Unreadable(error)) => Err(CliError::Unreadable(error.to_string())),
    }
}

/// The diagnostic of a failed run cycle; an error without a code is a defect of Mergus.
fn of_run(error: &RunError) -> Result<Diagnostic, CliError> {
    error
        .code()
        .map(|code| Diagnostic::of_code(code, error.to_string()))
        .ok_or_else(|| CliError::Internal(error.to_string()))
}

/// The run parameters: `$run_date` is the day the run of `request` starts.
fn parameters(request: &PlanRequest) -> RunParameters {
    let days = request
        .run_start
        .map_or(0, Instant::unix_seconds)
        .div_euclid(SECONDS_PER_DAY);
    RunParameters {
        run_date: i32::try_from(days).unwrap_or_default(),
        ..RunParameters::default()
    }
}
