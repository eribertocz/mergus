//! `mergus run [<selection>]` and `mergus backfill <model> --from <date> [--to <date>]`
//! (MG-REQ-0710): stages 1 to 4 as `plan` does them, then stage 5 into candidates in work,
//! through the run cycle of `mergus-cycle`, then stage 6 when every step succeeded or was
//! skipped (MG-REQ-0710.3, MG-REQ-0719).

use crate::commands::cycle::Ending;
use mergus_contracts::{Diagnostic, Told, text};
use mergus_cycle::{
    Asked, ProjectView, Ran, Reuse, Run, RunError, SharedLock, Stage, Stop, WorkContext,
    check_stores, reused, run_parameters, run_stages, sharing, warning_diagnostic, with_share,
};
use mergus_ports::{Database, Python};
use mergus_project::ReadProject;
use mergus_publish::{Held, PublishTarget};

use std::path::Path;

mod check;
mod finish;
mod progress;
pub(crate) mod publication;
mod quality;
mod report;

pub(crate) use check::check;
use finish::ended;
use progress::Progress;

use crate::commands::args::Invocation;
use crate::commands::asked::asked;
use crate::commands::error::CommandError;
use crate::commands::force_schema;
use crate::commands::freshness;
use crate::commands::halt::Halt;
use crate::commands::lease;
use crate::commands::limits;
use crate::commands::metrics;
use crate::commands::models::{self, Opened};
use crate::commands::moving::moved_meanwhile;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use publication::{Origin, RunContext, Stage6};

/// Runs stages 1 to 6 for `invocation` and returns the exit code the run itself ends with,
/// 7 when cancelled, with its diagnostics. An error in stages 1 to 4 executes nothing
/// (MG-REQ-0710.1). The commit the run is built from is found before it plans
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
    stage1
        .and_then(|mut stage1| {
            ready(ports, invocation, &mut stage1, output)?;
            begun(ports, invocation, &stage1, output)
        })
        .or_else(Halt::ending)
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
    let mut cycle = begin(ports, invocation, (read, &zone), output.run_id()).map_err(Stop::from)?;
    // MG-REQ-1102.6: the finalizer removes the scratch directory and the run lock after the
    // journal load, the report and the lease; the run keeps its lock until then.
    output.keep_zone(cycle.hand_over());
    if let Some(moved) = moved_meanwhile(ports, &read.root, &read.configuration)? {
        return Err(moved.into());
    }
    // MG-REQ-0734.1: the lease is taken after the run lock and before anything is extracted
    // or changed.
    let taken = match &stage1.target {
        Some(target) => Some(
            lease::take(
                ports,
                invocation,
                &read.root,
                &target.warehouse,
                output.run_id(),
            )?
            .map_err(|diagnostic| *diagnostic)?,
        ),
        None => None,
    };
    // MG-REQ-0530.3: a store that moved is whole, or the run stops before it writes anything. It
    // is opened under the run lock and the lease, so never while another run commits to it.
    let misplaced = check_stores(&ports.cycle(), stage1.database, &stage1.view);
    if !misplaced.is_empty() {
        return Err(misplaced.into());
    }
    let (held, shared) = taken.unzip();
    let begun = Begun {
        stage1,
        reuse: reuse.as_ref(),
        origin: Origin::of(ports, every, &read.root),
        held,
        shared: shared.flatten(),
        work: &zone,
    };
    let (code, mut diagnostics) = execute(ports, invocation, (begun, cycle), output)?;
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
    if let Some(lost) = metrics::lost(ports.files, &read.root, &read.configuration, ports.env) {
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
    held: Option<Held<'s>>,
    /// The lock of the run that another computer sees (MG-REQ-0540.4).
    shared: Option<SharedLock>,
    /// The work folder of the project.
    work: &'s Path,
}

/// Stages 2 to 6 of `begun` in its run cycle `cycle`, under its lease renewed every 30
/// seconds (MG-REQ-0734.3), with DuckDB spilling into the run's scratch directory.
fn execute<'s>(
    ports: &'s Ports<'_>,
    invocation: &Invocation,
    (begun, cycle): (Begun<'s>, Run<'s>),
    output: &mut Output<'_>,
) -> Result<Ending, Halt> {
    let Stage1 {
        view,
        asked,
        python,
        database,
        ..
    } = begun.stage1;
    let read = &view.read;
    // MG-REQ-1053.2: DuckDB spills into the run's private scratch directory, removed with it.
    let spilling = database.spilling_to(cycle.scratch());
    let database = spilling.as_deref().unwrap_or(*database);
    let shared = sharing(database).map_err(CommandError::Port)?;
    let (database, cycle) = with_share(shared.as_ref(), database, cycle);
    let context = WorkContext {
        ports: ports.cycle(),
        database,
        python: python.as_deref(),
        scratch: cycle.scratch().to_path_buf(),
        parameters: run_parameters(&asked.request),
    };
    let stage = Stage {
        context: &context,
        cycle: &cycle,
        read,
        every: &view.every,
        asked: &asked.models,
        reuse: begun.reuse,
        target: begun.stage1.target.as_ref(),
    };
    let renewed = lease::renewing(begun.held.as_ref(), || {
        stages(ports, invocation, (&begun, &stage), output)
    });
    // MG-REQ-1102.6: the finalizer removes the lease after the journal load and the report,
    // and it expires when the run could not be reported.
    if !matches!(renewed, Err(Halt::Failed(_)))
        && let (Some(held), Some(target)) = (begun.held, &begun.stage1.target)
    {
        output.keep_lease(target.warehouse.clone(), (held.detach(), begun.shared));
    }
    let (ran, stage6) = renewed?;
    let held = (stage6, ran.warnings);
    Ok(ended(&ran.outcome, &ran.plan, held, output)?)
}

/// Stages 2 to 6 of `begun` as `stage`: what it ran, then what it published, or why nothing was.
fn stages(
    ports: &Ports<'_>,
    invocation: &Invocation,
    (begun, stage): (&Begun<'_>, &Stage<'_, '_>),
    output: &mut Output<'_>,
) -> Result<(Ran, Option<Stage6>), Halt> {
    let (read, cycle) = (stage.read, stage.cycle);
    let request = &begun.stage1.asked.request;
    let ran = run_stages(stage, request, &mut Progress::new(output, read))?;
    let run_id = output.run_id().to_owned();
    let mut run = RunContext::new(
        &run_id,
        (begun.work, cycle.scratch()),
        stage.context.database,
        begun.reuse,
    );
    run.force_reason = force_schema::reason(invocation);
    run.origin = begun.origin.clone();
    let held = begun.held.as_ref();
    run.lease = held.map(|held| held as &dyn mergus_publish::PointerLease);
    // MG-REQ-0259.3 and MG-REQ-0732.2: the tables in breach at publication are `stale`.
    let facts = freshness::facts(ports, &read.root, &ran.loads);
    let breaches = freshness::breaches(ports, read, &facts);
    run.breaches = Some(&breaches);
    run.extracted = facts.last_checked;
    run.named = ran.named.clone();
    let (plan, outcome) = (&ran.plan, &ran.outcome);
    let stage6 = publication::after_stage5(ports, &run, read, plan, stage.target, outcome, output);
    Ok((ran, stage6))
}

/// Begins the run `run_id` of `read` in the work folder `work` with its limits (MG-REQ-0718) and the
/// `wall_time` of its models (MG-REQ-0739.2).
fn begin<'a>(
    ports: &'a Ports<'_>,
    invocation: &Invocation,
    (read, work): (&'a ReadProject, &'a Path),
    run_id: &str,
) -> Result<Run<'a>, RunError> {
    Run::begin_with_limits(
        ports.files,
        work,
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

/// What stage 1 gives a run.
struct Stage1<'p> {
    view: ProjectView,
    asked: Asked,
    /// The Python of its Polars steps, `None` without a `.py` model.
    python: Option<Box<dyn Python>>,
    database: &'p dyn Database,
    /// Where the run publishes; `None` when it does not.
    target: Option<PublishTarget>,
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
        let asked = asked(ports, invocation, view)?;
        Ok((asked, ports.cycle().needed_database()?))
    })?;
    let target = publication::target(ports, &view)?;
    Ok(Stage1 {
        view,
        asked,
        python,
        database,
        target,
    })
}
