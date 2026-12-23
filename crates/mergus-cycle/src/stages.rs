//! Stages 2 to 5 of a run inside its run cycle: the plan, the gates, the inputs, the work and
//! its execution (MG-REQ-0710.1, MG-REQ-0704), said to a [`RunProgress`] as they go.

mod extracted;
mod lineage;
mod tested;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_contracts::Diagnostic;
use mergus_load::RunInputs;
use mergus_plan::{Cleared, GateReport, Plan, PlanRequest};
use mergus_project::ReadProject;
use mergus_publish::{PublishTarget, TestPlan};

use crate::compute::{Described, WorkContext, run_inputs, stored, work};
use crate::planning::{
    Left, blocked, give_tokens, joined, last_tokens, not_shared, plan, plan_and_gates, results,
    schemas,
};
use crate::view::prepare_own_raw;
use crate::{
    Adopted, CycleError, Executed, Intermediates, Reuse, Run, RunError, StepEvents, Stop, Work,
};

/// Rows of a table of ops.
pub type Rows = Vec<serde_json::Map<String, serde_json::Value>>;

/// What a run says while it goes: of its plans, its gates, its loads and its steps. A run stops
/// where a method fails: nothing it did is lost, since its finalizer still runs.
pub trait RunProgress: StepEvents {
    /// `plan` was made for the run of `read`; a second plan, made after the extractions,
    /// replaces the first (MG-REQ-0704.3).
    fn planned(&mut self, plan: &Plan, read: &ReadProject);

    /// The gates found `gates` in the first plan.
    fn gated(&mut self, gates: &GateReport);

    /// Stage 5 is about to execute `plan`.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be said.
    fn executing(&mut self, plan: &Plan) -> Result<(), CycleError>;

    /// The steps of the plan have ended.
    ///
    /// # Errors
    ///
    /// Fails with the first step event that could not be said.
    fn executed(&mut self) -> Result<(), CycleError>;

    /// The run committed `loads`, the rows of `ops.loads`.
    ///
    /// # Errors
    ///
    /// Fails when they cannot be journaled.
    fn loaded(&mut self, loads: &Rows) -> Result<(), CycleError>;

    /// The results of the run read what `lineage`, the rows of `ops.lineage`, says
    /// (MG-REQ-1122.6).
    ///
    /// # Errors
    ///
    /// Fails when they cannot be journaled.
    fn read(&mut self, lineage: &Rows) -> Result<(), CycleError>;

    /// `line`, one thing the run found.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be said.
    fn note(&mut self, line: &str) -> Result<(), CycleError>;
}

/// What stages 2 to 5 work with.
#[derive(Clone, Copy)]
pub struct Stage<'s, 'a> {
    /// What the works of the run need.
    pub context: &'s WorkContext<'a>,
    /// The run cycle, which the caller finishes.
    pub cycle: &'s Run<'a>,
    /// The project, as its environment sees it.
    pub read: &'s ReadProject,
    /// The models the selection names.
    pub asked: &'s BTreeSet<String>,
    /// What the run reuses from `prod`.
    pub reuse: Option<&'s Reuse<'s>>,
    /// Where the run publishes; `None` when it publishes nothing.
    pub target: Option<&'s PublishTarget>,
}

/// Stage 5 of a run that was not refused.
#[derive(Debug)]
pub struct Ran {
    /// The plan executed, or the first one when the extractions did not all end.
    pub plan: Plan,
    /// How its execution ended.
    pub outcome: Result<Executed, RunError>,
    /// The warnings of the columns the PII detector held (MG-REQ-0406.2) and of very late rows
    /// (MG-REQ-0420.2).
    pub warnings: Vec<Diagnostic>,
    /// The rows of its loads (MG-REQ-1102.2).
    pub loads: Rows,
    /// The result file of each model the tests name (MG-REQ-0803.4).
    pub named: BTreeMap<String, PathBuf>,
}

/// Stages 2 to 5 of the run of `request`. The first plan, made with the raw tokens of the last
/// loads, says what to check and to extract; the one executed is made after the extractions
/// (MG-REQ-0704.3). In an environment other than `prod`, a plan that would write a table of the
/// current `prod` manifest stops before stage 5 (MG-REQ-1202.2).
///
/// # Errors
///
/// Stops with the diagnostics of stages 2 to 4, when nothing was executed, or once the sources
/// were extracted, before any segment.
pub fn run_stages<P: RunProgress>(
    stage: &Stage<'_, '_>,
    request: &PlanRequest,
    progress: &mut P,
) -> Result<Ran, Stop> {
    let Stage { context, read, .. } = *stage;
    let mut request = request.clone();
    if let Some(reuse) = stage.reuse {
        reuse.give(&mut request);
    }
    prepare_own_raw(&context.ports, &read.root)?;
    let store = stored::of_project(&context.ports, context.database, read)?;
    let (first, cleared) = checked(stage, store.as_ref(), &mut request, progress)?;
    let tests = tested::of_run(stage)?;
    let of_first = tested::of_plan(stage, &tests, &first);
    let left = results(stage, (&request, &first, &of_first), &Left::new())?;
    let inputs = run_inputs(context, read, &first)?;
    let schemas = schemas(context.ports.files, &left)?;
    let described = work(context, read, &first, &inputs, schemas)?;
    let ready = Ready {
        first,
        cleared: &cleared,
        inputs: &inputs,
        described,
        store,
        left,
        tests,
    };
    let ended = match stage5(stage, request, ready, progress) {
        // Its loads were committed: they are told before why it stopped.
        Err(Stop::Refused(diagnostics)) => Err(diagnostics),
        ended => Ok(ended?),
    };
    told(&inputs, ended, progress)
}

/// What the run of `ended` did, once the loads and what the detector says of `inputs` are told.
fn told<P: RunProgress>(
    inputs: &RunInputs<'_>,
    ended: Result<Ended, Vec<Diagnostic>>,
    progress: &mut P,
) -> Result<Ran, Stop> {
    let loads = inputs.committed_loads();
    progress.loaded(&loads)?;
    let (lines, late) = extracted::loads(&inputs.reported());
    say(progress, &lines)?;
    let (passed, mut warnings) = extracted::detected(&inputs.detected());
    say(progress, &passed)?;
    warnings.extend(late);
    match ended {
        Ok((plan, outcome, named)) => Ok(Ran {
            plan,
            outcome,
            warnings,
            loads,
            named,
        }),
        Err(mut diagnostics) => {
            diagnostics.extend(warnings);
            Err(diagnostics.into())
        }
    }
}

/// Says each of `lines`.
fn say<P: RunProgress>(progress: &mut P, lines: &[impl ToString]) -> Result<(), CycleError> {
    lines
        .iter()
        .try_for_each(|line| progress.note(&line.to_string()))
}

/// Stages 3 and 4: the first plan of `request`, given the raw tokens of the last loads, and
/// the proof that it passed the gates.
fn checked<P: RunProgress>(
    stage: &Stage<'_, '_>,
    store: Option<&Intermediates<'_>>,
    request: &mut PlanRequest,
    progress: &mut P,
) -> Result<(Plan, Cleared), Stop> {
    let (ports, read) = (&stage.context.ports, stage.read);
    // Why the tokens of the last loads, or the stored intermediates, cannot be read is said
    // once the gates passed: a gate can name the cause.
    let mut unread = give_tokens(ports, read, request)?;
    if let (Some(store), None) = (store, &unread) {
        match store.stored() {
            Ok(found) => request.stored = found,
            Err(failure) => unread = Some(refused(failure.into())?),
        }
    }
    let given = (&*request, stage.cycle.available());
    let (plan, (), gates) = plan_and_gates(ports, read, given, |plan| {
        progress.planned(plan, read);
        not_shared(stage.reuse, ports.env, plan)
    })?;
    progress.gated(&gates);
    let cleared = gates.clear().map_err(|found| blocked(found.errors()))?;
    unread.map_or(Ok((plan, cleared)), Err)
}

/// `stop` when it refuses the project, which can wait for the gates.
///
/// # Errors
///
/// Stops with `stop` when it cannot.
fn refused(stop: Stop) -> Result<Stop, Stop> {
    match stop {
        Stop::Refused(_) => Ok(stop),
        Stop::Cancelled | Stop::Failed(_) => Err(stop),
    }
}

/// What stage 5 starts from.
struct Ready<'r, 'w> {
    /// The first plan, which stage 4 cleared.
    first: Plan,
    cleared: &'r Cleared,
    /// Its inputs and the works of its models.
    inputs: &'r RunInputs<'w>,
    described: Described<'w>,
    /// The raw store of the intermediates (MG-REQ-0526).
    store: Option<Intermediates<'w>>,
    /// The result of each model it reads and leaves out (MG-REQ-0717.1).
    left: Left,
    /// The tests of the run.
    tests: TestPlan,
}

/// The plan a run ended with, how, and the result file of each model its tests name.
type Ended = (Plan, Result<Executed, RunError>, Left);

/// Stage 5: runs the extractions, makes the plan once more with the raw tokens they left, and
/// executes that plan (MG-REQ-0704.3), each reused model that a computed step reads read
/// pinned from `prod` (MG-REQ-1203.2). A run whose extractions did not all end has the first
/// plan, and executes nothing of it.
fn stage5<'w, 'a: 'w, P: RunProgress>(
    stage: &Stage<'_, 'a>,
    mut request: PlanRequest,
    ready: Ready<'_, 'w>,
    progress: &mut P,
) -> Result<Ended, Stop> {
    let Stage { context, read, .. } = *stage;
    let (cleared, inputs, tests) = (ready.cleared, ready.inputs, ready.tests);
    let (first, mut left) = (ready.first, ready.left);
    match stage.cycle.extract(cleared, inputs.extractions()) {
        Ok(None) => {}
        Ok(Some(ended)) => return Ok((first, Ok(ended), Left::new())),
        Err(error) => return Ok((first, Err(error), Left::new())),
    }
    let plan = if inputs.extractions().is_empty() {
        first
    } else {
        let (plan, now) = plan_again(stage, &mut request, (&tests, &left), progress)?;
        left = now;
        plan
    };
    let tests = tested::of_plan(stage, &tests, &plan);
    let named = tests.named(&plan);
    let results = (ready.store.as_ref(), left);
    let adopted = with_results(stage, (&plan, &request), &named, results)?;
    let of_stage5 = tested::of_stage5(stage, &plan, &tests)?;
    let adopted = adopted.with_tests(&of_stage5);
    let columns = lineage::Columns::of(&ready.described);
    progress.executing(&plan)?;
    say(progress, &joined(read, stage.asked, &plan))?;
    say(progress, &ready.described.numbered)?;
    let mut work = ready.described.of_plan(context, &plan, inputs);
    if let Some(store) = ready.store {
        work.models = store.storing(&plan, work.models);
    }
    let (outcome, computed) = executed(stage, (&adopted, cleared), work, progress)?;
    let ended = matches!(outcome, Ok(Executed::Finished { .. }));
    let written = lineage::written(read, &plan, &computed, ended);
    let parser = context.ports.sql_parser;
    progress.read(&lineage::of_models(parser, (read, &columns), &written)?)?;
    let named = tested::files(stage, &adopted, &named);
    Ok((plan, outcome, named))
}

/// Runs the steps of the plan `adopted`, which passed the gates, with `work`: how it ended, and
/// the models whose step succeeded.
fn executed<P: RunProgress>(
    stage: &Stage<'_, '_>,
    (adopted, cleared): (&Adopted<'_>, &Cleared),
    mut work: Work<'_>,
    progress: &mut P,
) -> Result<(Result<Executed, RunError>, Vec<String>), CycleError> {
    let mut computed = lineage::Computed {
        events: &mut *progress,
        models: Vec::new(),
    };
    let run = stage.cycle;
    let outcome = run.execute_with_events(adopted, cleared, &mut work, &mut computed);
    let models = computed.models;
    progress.executed()?;
    Ok((outcome, models))
}

/// The plan of `request` with the raw tokens the extractions left, and the result of each model
/// it reads and leaves out, of the fingerprint it has now (MG-REQ-0711.2, MG-REQ-0717.1): one
/// `left` holds may be old. Its tests are those of `tests`.
fn plan_again<P: RunProgress>(
    stage: &Stage<'_, '_>,
    request: &mut PlanRequest,
    (tests, left): (&TestPlan, &Left),
    progress: &mut P,
) -> Result<(Plan, Left), Stop> {
    request.versions = last_tokens(&stage.context.ports, stage.read)?;
    let plan = plan(stage.read, request, stage.cycle.available())?;
    progress.planned(&plan, stage.read);
    let tests = tested::of_plan(stage, tests, &plan);
    let now = results(stage, (request, &plan, &tests), left)?;
    Ok((plan, now))
}

/// `plan`, made of `request`, adopted by the run cycle (MG-REQ-0707.2) with the results that are
/// not in work: those of `prod` (MG-REQ-1203.2) and of the raw `store` that its steps read or
/// that are in `named`, and those of the models it leaves out, `left`.
fn with_results<'p>(
    stage: &Stage<'_, '_>,
    (plan, request): (&'p Plan, &PlanRequest),
    named: &BTreeSet<String>,
    (store, left): (Option<&Intermediates<'_>>, Left),
) -> Result<Adopted<'p>, Stop> {
    let scratch = stage.cycle.scratch();
    let mut adopted = stage.cycle.adopt(plan)?;
    if let Some(reuse) = stage.reuse {
        adopted = adopted.with_pinned(reuse.pinned(stage.context, (plan, named), scratch)?);
    }
    let adopted = stored::given(store, (request, named), adopted, scratch)?;
    Ok(adopted.with_pinned(left))
}
