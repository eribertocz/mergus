//! `mergus run [<selection>]` and `mergus backfill <model> --from <date> [--to <date>]`
//! (MG-REQ-0710): stages 1 to 4 as `plan` does them, then stage 5 into candidates in work,
//! through the run cycle of `mergus-cycle`, then stage 6 when every step succeeded or was
//! skipped (MG-REQ-0710.3, MG-REQ-0719). It loads raw first, also when its models have errors
//! (MG-REQ-0754, MG-REQ-0756).

use std::collections::BTreeSet;

use crate::commands::cycle::Ending;
use mergus_contracts::{Diagnostic, Told, text};
use mergus_cycle::{
    Asked, CycleError, GoesOn, Loading, ProjectView, Ran, Reuse, Stage, forget_loads, reused,
    run_stages, warning_diagnostic,
};
use mergus_ports::{Database, Python};
use mergus_project::{ReadProject, called};
use mergus_publish::PublishTarget;

mod check;
mod finish;
mod hold;
mod progress;
pub(crate) mod publication;
mod quality;
mod report;

pub(crate) use check::check;
use finish::ended;
pub(crate) use hold::Hold;
pub(crate) use progress::Progress;

use crate::commands::args::Invocation;
use crate::commands::asked::asked;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::force_schema;
use crate::commands::freshness;
use crate::commands::halt::Halt;
use crate::commands::lease;
use crate::commands::load;
use crate::commands::loads;
use crate::commands::metrics;
use crate::commands::models::{self, Opened};
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::table::{ACCEPT, REASON};
use publication::{Origin, RunContext, Stage6};

/// Runs stages 1 to 6 for `invocation` and returns the exit code the run itself ends with,
/// 7 when cancelled, with its diagnostics. An error in stages 1 to 4 computes nothing
/// (MG-REQ-0710.1), and raw is loaded all the same (MG-REQ-0756.1). The commit the run is built from is found before it plans
/// (MG-REQ-1209.3).
///
/// # Errors
///
/// Fails when the project cannot be found or read, an argument is invalid, no DuckDB is
/// available, or the run cannot be reported.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Ending, CommandError> {
    let stage1 = match stage1(ports, invocation, output.run_id()) {
        Err(Halt::Failed(_)) if ports.cancel.is_cancelled() => return Halt::Cancelled.ending(),
        stage1 => stage1,
    };
    let ended = match stage1 {
        Ok(mut stage1) => ready(ports, invocation, &mut stage1, output)
            .and_then(|()| begun(ports, invocation, &stage1, output)),
        Err(Halt::Refused(problems)) => loaded_first(ports, invocation, problems, output),
        Err(halt) => Err(halt),
    };
    ended.or_else(Halt::ending)
}

/// Loads raw for a run whose models have the errors `problems` and says them (MG-REQ-0756.1). When
/// that was the first load of tables that lacked only their declaration, and nothing else is wrong,
/// the run goes on with what it loaded (MG-REQ-0609.4).
fn loaded_first(
    ports: &Ports<'_>,
    invocation: &Invocation,
    mut problems: Vec<Diagnostic>,
    output: &mut Output<'_>,
) -> Result<Ending, Halt> {
    let ((code, found), declared) = load::before_errors(ports, invocation, &problems, output)?;
    let is_loaded = code == exit::SUCCESS && found.iter().all(|diagnostic| diagnostic.warning);
    if declared {
        match stage1(ports, invocation, output.run_id()) {
            Ok(mut stage1) if is_loaded => {
                // The run takes the lock and the lease again, which the loads hold.
                output.hand_over()?;
                stage1.goes_on = GoesOn::Always;
                ready(ports, invocation, &mut stage1, output)?;
                let (code, diagnostics) = begun(ports, invocation, &stage1, output)?;
                return Ok((code, [diagnostics, found].concat()));
            }
            Ok(_) => problems.clear(),
            Err(Halt::Refused(now)) => problems = now,
            Err(halt) => return Err(halt),
        }
    }
    Ok((code, [problems, found].concat()))
}

/// Finds what the run of `stage1` publishes with, before it writes anything: the Menura that checks
/// its metrics, found or downloaded (MG-REQ-0221), or that it may publish without any
/// (MG-REQ-0751).
fn ready(
    ports: &Ports<'_>,
    invocation: &Invocation,
    stage1: &mut Stage1<'_>,
    output: &mut Output<'_>,
) -> Result<(), Halt> {
    let Some(target) = &mut stage1.target else {
        return Ok(());
    };
    let Some(model) = &target.model else {
        return without_metrics(ports, invocation, &stage1.view.read, output);
    };
    let found = metrics::menura(ports, &stage1.view.read.root, model, true)
        .map_err(|error| Diagnostic::of_code(error.code(), error.text()))?;
    for notice in &found.notices {
        output.progress(notice)?;
    }
    target.menura = found.program;
    Ok(())
}

/// The run of `stage1`, once its run lock and its lease are taken, with the warnings of its
/// files: the Python functions applied to rows never fail the run (MG-REQ-0689).
fn begun(
    ports: &Ports<'_>,
    invocation: &Invocation,
    stage1: &Stage1<'_>,
    output: &mut Output<'_>,
) -> Result<Ending, Halt> {
    let ProjectView { read, every } = &stage1.view;
    let reuse = reused(&ports.cycle(), &stage1.view)?;
    let zone = ports.cycle().work(&read.root, &read.configuration)?;
    let warehouse = stage1.target.as_ref().map(|target| &target.warehouse);
    let of_project = (&stage1.view, stage1.database, zone.as_path());
    let hold = Hold::take(ports, invocation, of_project, warehouse, output)?;
    let begun = Begun {
        stage1,
        reuse: reuse.as_ref(),
        origin: Origin::of(ports, every, &read.root),
    };
    let (code, mut diagnostics) = execute(ports, invocation, (begun, hold), output)?;
    diagnostics.extend(read.warnings.iter().map(warning_diagnostic));
    Ok((code, diagnostics))
}

/// Says that the project publishes without metrics (MG-REQ-0751.5), once its environment loses
/// none by it, or the run forces it, which is recorded as the forced schema gate is
/// (MG-REQ-0751.4, MG-REQ-0233).
fn without_metrics(
    ports: &Ports<'_>,
    invocation: &Invocation,
    read: &ReadProject,
    output: &mut Output<'_>,
) -> Result<(), Halt> {
    if let Some(lost) =
        mergus_publish::lost_metrics(ports.files, &read.root, &read.configuration, ports.env)
    {
        let Some(reason) = force_schema::reason(invocation) else {
            return Err(lost.into());
        };
        force_schema::report_lost(output, &lost, reason)?;
    }
    Ok(output.progress(&text!("runtime-no-metrics"))?)
}

/// What a run has once its run lock and its lease are taken.
struct Begun<'s> {
    stage1: &'s Stage1<'s>,
    reuse: Option<&'s Reuse<'s>>,
    origin: Origin,
}

/// Stages 2 to 6 of `begun`, under its lease renewed every 30 seconds (MG-REQ-0734.3).
fn execute<'s>(
    ports: &'s Ports<'_>,
    invocation: &Invocation,
    (begun, hold): (Begun<'s>, Hold<'s>),
    output: &mut Output<'_>,
) -> Result<Ending, Halt> {
    let stage1 = begun.stage1;
    let read = &stage1.view.read;
    let mut loading = loads::of_run(invocation, read, &stage1.asked)?;
    if stage1.goes_on != GoesOn::default() {
        loading.goes_on = stage1.goes_on;
    }
    if let Some(ops) = output.ops() {
        ops.keep_project(read);
        ops.goes_on_without(&loading.without, invocation.value(REASON));
    }
    let accepted = accepted(invocation, read)?;
    let python = stage1.python.as_deref();
    let (worked, lease) = hold.working(ports, python, |context, cycle, held| {
        let stage = Stage {
            context,
            cycle,
            read,
            every: &stage1.view.every,
            asked: &stage1.asked.models,
            reuse: begun.reuse,
            target: stage1.target.as_ref(),
            accepted: &accepted,
        };
        lease::renewing(held, || {
            stages(ports, invocation, (&begun, &stage, held), &loading, output)
        })
    });
    if let (Some(lease), Some(target)) = (lease, &stage1.target) {
        output.keep_lease(target.warehouse.clone(), lease);
    }
    let (ran, stage6) = worked?;
    if !ran.missing.is_empty() {
        output.loads_failed(&ran.missing);
    }
    let held = (stage6, ran.diagnostics);
    Ok(ended(&ran.outcome, ran.plan.as_ref(), held, output)?)
}

/// The loads of `loading` and stages 2 to 6 of `begun` as `stage`: what it ran, then what it
/// published, or why nothing was.
fn stages(
    ports: &Ports<'_>,
    invocation: &Invocation,
    (begun, stage, held): (
        &Begun<'_>,
        &Stage<'_, '_>,
        Option<&mergus_publish::Held<'_>>,
    ),
    loading: &Loading<'_>,
    output: &mut Output<'_>,
) -> Result<(Ran, Option<Stage6>), Halt> {
    let (read, cycle) = (stage.read, stage.cycle);
    let request = &begun.stage1.asked.request;
    let ran = run_stages(stage, request, loading, &mut Progress::new(output, read))?;
    let Some(plan) = &ran.plan else {
        return Ok((ran, None));
    };
    let run_id = output.run_id().to_owned();
    let work = stage.context.work.as_path();
    let mut run = RunContext::new(
        &run_id,
        (work, cycle.scratch()),
        stage.context.database,
        begun.reuse,
    );
    run.force_reason = force_schema::reason(invocation);
    run.origin = begun.origin.clone();
    run.lease = held.map(|held| held as &dyn mergus_publish::PointerLease);
    // MG-REQ-0259.3 and MG-REQ-0732.2: the tables in breach at publication are `stale`.
    let facts = freshness::facts(ports, &read.root, &ran.loads);
    let breaches = freshness::breaches(ports, read, &facts);
    run.breaches = Some(&breaches);
    run.older = ran.older.clone();
    run.extracted = facts.last_checked;
    run.named = ran.named.clone();
    run.accepted = ran.accepted.clone();
    let outcome = &ran.outcome;
    let stage6 = publication::after_stage5(ports, &run, read, plan, stage.target, outcome, output);
    if outcome.is_ok() && !matches!(stage6, Some(Stage6::Failed(_) | Stage6::Cancelled)) {
        forget_loads(&stage.context.ports, work).map_err(CommandError::Port)?;
    }
    Ok((ran, stage6))
}

/// The tables of `--accept`, by their names in the project, however they are written
/// (MG-REQ-0608).
///
/// # Errors
///
/// Fails with [`CycleError::UnknownName`] for one that no model of `read` makes.
fn accepted(invocation: &Invocation, read: &ReadProject) -> Result<BTreeSet<String>, CycleError> {
    let names = || read.models.iter().map(|it| it.declaration.name.as_str());
    let given = invocation.values(ACCEPT);
    given
        .iter()
        .map(|given| match called(given, names()) {
            Some(name) => Ok(name.to_owned()),
            None => Err(CycleError::unknown("model", given, names())),
        })
        .collect()
}

/// What stage 1 gives a run.
struct Stage1<'p> {
    view: ProjectView,
    asked: Asked,
    /// The Python of its Polars steps, `None` without a `.py` model.
    python: Option<Box<dyn Python>>,
    database: &'p dyn Database,
    /// Where the run publishes; `None` when it does not.
    target: Option<PublishTarget>,
    /// Whether it goes on with loads that it made before its models could be read.
    goes_on: GoesOn,
}

/// Stage 1 of the run `run_id` of `invocation`: its project and its request, seen from the
/// environment of `ports` (MG-REQ-1206.2), and where the run publishes, refused before anything
/// is executed when it cannot (MG-REQ-0719.4, .6).
fn stage1<'p>(
    ports: &Ports<'p>,
    invocation: &Invocation,
    run_id: &str,
) -> Result<Stage1<'p>, Halt> {
    let Opened {
        view,
        python,
        asked: (asked, database),
    } = models::open(ports, run_id, |view| {
        let asked = asked(ports, invocation, view).map_err(Halt::whatever_the_models)?;
        Ok((asked, ports.cycle().needed_database()?))
    })?;
    let target = publication::target(ports, &view).map_err(Halt::whatever_the_models)?;
    Ok(Stage1 {
        view,
        asked,
        python,
        database,
        target,
        goes_on: GoesOn::default(),
    })
}
