//! `mergus run [<selection>]` and `mergus backfill <model> --from <date> [--to <date>]`
//! (MG-REQ-0710): stages 1 to 4 as `plan` does them, then stage 5 into candidates in work,
//! through the run cycle of `mergus-runtime`, then stage 6 when every step succeeded or was
//! skipped (MG-REQ-0710.3, MG-REQ-0719).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_plan::{
    Backfill, Cleared, Gate, GateCheck, GateInput, Instant, Plan, PlanError, PlanRequest,
    determinism, evaluate, type_passport,
};
use mergus_ports::{Database, PortError, Python};
use mergus_project::RunParameters;
use mergus_runtime::{
    Executed, PublishTarget, ReadError, ReadPorts, ReadProject, Run, RunError, RunReport,
    child_environment, plan_models, plan_project, read_project, scratch_dir,
};

use crate::args::Invocation;
use crate::commands::{Command, EXCLUDE, FROM, MAX_PARALLEL, MODEL, SELECTION, TO};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::exit;
use crate::inputs::run_inputs;
use crate::limits;
use crate::models::{self, Project};
use crate::output::{ENVIRONMENT, Output};
use crate::planning::{refresh_diagnostics, steps};
use crate::publication::{self, RunContext, Stage6};
use crate::run::Ports;
use crate::selection::select;
use crate::settings::max_parallel;
use crate::step_events::Events;
use crate::work::{Context, work};

/// The phase whose checks the gates this phase does not check wait for.
const LATER: &str = "0.5";

const SECONDS_PER_DAY: i64 = 86_400;

/// The code of a project whose Python cannot run its Polars steps (MG-REQ-0617.4).
const NO_PYTHON: &str = "MG-0629";

/// Runs stages 1 to 5 for `invocation` and returns the exit code the run itself ends with,
/// 7 when cancelled, with its diagnostics. An error in stages 1 to 4 executes nothing
/// (MG-REQ-0710.1).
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
    let request = request(ports, invocation, &project)?;
    let database = ports.database.ok_or(CliError::NoDatabase)?;
    let python = match interpreter(ports, &project, output.run_id())? {
        Ok(python) => python,
        Err(diagnostic) => return Ok((exit::SUCCESS, vec![*diagnostic])),
    };
    let (read, target) = match read_stage(ports, database, python.as_deref(), &project.root)? {
        Ok(read) => read,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    let cycle = Run::begin_with_limits(
        ports.files,
        &project.root,
        output.run_id(),
        ports.cancel.clone(),
        limits::of(invocation, limits::of_project(&read.configuration)),
        ports.clock,
    );
    let cycle = match cycle {
        Ok(cycle) => cycle,
        Err(error) => return Ok((exit::SUCCESS, vec![of_run(&error)?])),
    };
    let context = Context {
        ports,
        database,
        python: python.as_deref(),
        scratch: cycle.scratch().to_path_buf(),
        parameters: parameters(ports),
    };
    // A run that ends before stage 5 is finalized when `cycle` is dropped (MG-REQ-0709.1).
    let (plan, outcome) = match stages(&context, &project, &read, &request, &cycle, output)? {
        Staged::Refused(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
        Staged::Ran { plan, outcome } => (plan, outcome),
    };
    let run = RunContext {
        run_id: output.run_id(),
        scratch: cycle.scratch(),
    };
    // A failure of stage 6 is reported with the finalizer's warnings, never instead of them.
    let stage6 = publication::after_stage5(ports, &run, &read, &plan, target.as_ref(), &outcome)
        .unwrap_or_else(|error| Some(Stage6::Failed(Diagnostic::of_cli(&error))));
    ended(&cycle.finish(outcome), &plan, stage6, output)
}

/// The exit code and the diagnostics of the run `report` of `plan`, ended by `stage6` when
/// it ran, after its human summary, which names the manifest published (MG-REQ-0719.3); the
/// finalizer's failures are warnings after the run's own error (MG-REQ-0709.2).
fn ended(
    report: &RunReport,
    plan: &Plan,
    stage6: Option<Stage6>,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let (code, mut diagnostics) = match (&report.outcome, stage6) {
        (Ok(Executed::Finished { .. }), None) => {
            output.report(&publication::summary(plan, None))?;
            (exit::SUCCESS, Vec::new())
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
        (Ok(_), Some(Stage6::Failed(diagnostic))) => (exit::SUCCESS, vec![diagnostic]),
        (Ok(Executed::Cancelled), _) => {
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
    Ok((code, diagnostics))
}

/// How stages 2 to 5 ended.
enum Staged {
    /// Stages 2 to 4 refused the run, with these diagnostics; nothing was executed.
    Refused(Vec<Diagnostic>),
    /// Stage 5 ran the plan, with this outcome.
    Ran {
        plan: Box<Plan>,
        outcome: Result<Executed, RunError>,
    },
}

/// Stages 2 to 5 inside the run cycle `cycle`, which the caller finishes.
fn stages(
    context: &Context<'_>,
    project: &Project,
    read: &ReadProject,
    request: &PlanRequest,
    cycle: &Run<'_>,
    output: &mut Output<'_>,
) -> Result<Staged, CliError> {
    let plan = match plan_project(read, request, cycle.available()) {
        Ok(plan) => plan,
        Err(PlanError::Refresh(errors)) => {
            return Ok(Staged::Refused(refresh_diagnostics(project, &errors)));
        }
        Err(error) => return Err(CliError::Internal(error.to_string())),
    };
    let cleared = match gates(read)? {
        Ok(cleared) => cleared,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let inputs = match run_inputs(context, read, &plan)? {
        Ok(inputs) => inputs,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let mut work = match work(context, read, &plan, &inputs)? {
        Ok(work) => work,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let adopted = match cycle.adopt(&plan) {
        Ok(adopted) => adopted,
        Err(error) => return Ok(Staged::Refused(vec![of_run(&error)?])),
    };
    output.plan_ready(steps(&plan))?;
    let engines = engines(read);
    let mut events = Events::new(output, &engines);
    let outcome = cycle.execute_with_events(&adopted, &cleared, &mut work, &mut events);
    events.end()?;
    Ok(Staged::Ran {
        plan: Box::new(plan),
        outcome,
    })
}

/// The engine of the segment of each model: DuckDB for a `.sql` model, Polars for a `.py`
/// one (MG-REQ-0710.2).
fn engines(read: &ReadProject) -> BTreeMap<String, &'static str> {
    read.models
        .iter()
        .map(|model| {
            let engine = if model.options.path.ends_with(".py") {
                "polars"
            } else {
                "duckdb"
            };
            (model.options.name.clone(), engine)
        })
        .collect()
}

/// The plan request of `invocation`:the selection, or the backfilled model and its range
/// (MG-REQ-0657), and `max_parallel`.
fn request(
    ports: &Ports<'_>,
    invocation: &Invocation,
    project: &Project,
) -> Result<PlanRequest, CliError> {
    let backfill = invocation.command == Command::Backfill;
    let words = match invocation.value(MODEL) {
        Some(model) if backfill => vec![model],
        _ => invocation.values(SELECTION),
    };
    let selected = select(project, &words, invocation.value(EXCLUDE))?;
    let names: BTreeSet<String> = selected.into_keys().collect();
    let flag = invocation
        .value(MAX_PARALLEL)
        .map(|value| (MAX_PARALLEL, value));
    let setting = max_parallel(flag, ports.environment, ports.files)?;
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ENVIRONMENT, names);
    request.max_parallel = setting.value;
    if let (true, Some(model)) = (backfill, invocation.value(MODEL)) {
        request
            .backfill
            .insert(model.to_owned(), range(ports, invocation)?);
    }
    Ok(request)
}

/// The range of a backfill: `--from`, and `--to` or the run's start (MG-REQ-0657.1).
fn range(ports: &Ports<'_>, invocation: &Invocation) -> Result<Backfill, CliError> {
    let from_text = invocation.value(FROM).unwrap_or_default();
    let from = date(FROM, from_text)?;
    let to = match invocation.value(TO) {
        Some(text) => date(TO, text)?,
        None => Instant::from_unix_seconds(now_seconds(ports))
            .ok_or_else(|| CliError::Internal("the clock is out of range".to_owned()))?,
    };
    if to < from {
        return Err(CliError::InvertedBackfill {
            from: from_text.to_owned(),
            to: invocation.value(TO).unwrap_or_default().to_owned(),
        });
    }
    Ok(Backfill { from, to })
}

/// The date `YYYY-MM-DD` given to `option`.
fn date(option: &'static str, given: &str) -> Result<Instant, CliError> {
    let invalid = || CliError::InvalidDate {
        option,
        given: given.to_owned(),
    };
    let mut parts = given.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(invalid());
    };
    let digits = |text: &str, width: usize| {
        (text.len() == width && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (digits(year, 4), digits(month, 2), digits(day, 2))
    else {
        return Err(invalid());
    };
    let year = i32::try_from(year).map_err(|_| invalid())?;
    Instant::from_date(year, month, day).ok_or_else(invalid)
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

/// The read project, and where its run publishes; `None` when it does not.
type Stage1 = (ReadProject, Option<PublishTarget>);

/// Stage 1 through the runtime, every error at once (MG-REQ-0702), and where the run
/// publishes, refused before anything is executed when it cannot (MG-REQ-0719.4, .6).
fn read_stage(
    ports: &Ports<'_>,
    database: &dyn Database,
    python: Option<&dyn Python>,
    root: &Path,
) -> Result<Result<Stage1, Vec<Diagnostic>>, CliError> {
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python,
        database: Some(database),
    };
    match read_project(&read_ports, root) {
        Ok(read) => Ok(publication::target(ports, &read)?
            .map(|target| (read, target))
            .map_err(|diagnostic| vec![*diagnostic])),
        Err(ReadError::Invalid(files)) => Ok(Err(files
            .iter()
            .flat_map(|file| file.errors.iter().map(Diagnostic::of_project))
            .collect())),
        Err(ReadError::Unreadable(error)) => Err(CliError::Unreadable(error.to_string())),
    }
}

/// Stage 4: the gates this phase checks, the others waiting for a later phase.
fn gates(read: &ReadProject) -> Result<Result<Cleared, Vec<Diagnostic>>, CliError> {
    let models = plan_models(read);
    let checks = Gate::ALL
        .into_iter()
        .filter(|gate| *gate != Gate::Credentials)
        .map(|gate| {
            let check = match gate {
                Gate::TypePassport => GateCheck::Checked(type_passport(&models)),
                Gate::Determinism => GateCheck::Checked(determinism(&models)),
                _ => GateCheck::NotApplicable {
                    phase: LATER.to_owned(),
                },
            };
            (gate, check)
        })
        .collect();
    let input = GateInput {
        checks,
        ..GateInput::default()
    };
    let report = evaluate(&input).map_err(|error| CliError::Internal(error.to_string()))?;
    Ok(report.clear().map_err(|blocked| {
        blocked
            .errors()
            .iter()
            .map(|error| Diagnostic::of_code(error.code, error.to_string()))
            .collect()
    }))
}

/// The diagnostic of a failed run cycle; an error without a code is a defect of Mergus.
fn of_run(error: &RunError) -> Result<Diagnostic, CliError> {
    error
        .code()
        .map(|code| Diagnostic::of_code(code, error.to_string()))
        .ok_or_else(|| CliError::Internal(error.to_string()))
}

/// The run parameters: `$run_date` is the day the run starts.
fn parameters(ports: &Ports<'_>) -> RunParameters {
    let days = now_seconds(ports).div_euclid(SECONDS_PER_DAY);
    RunParameters {
        run_date: i32::try_from(days).unwrap_or_default(),
        ..RunParameters::default()
    }
}

fn now_seconds(ports: &Ports<'_>) -> i64 {
    let seconds = ports.clock.now().unix_nanos().div_euclid(1_000_000_000);
    i64::try_from(seconds).unwrap_or(i64::MAX)
}
