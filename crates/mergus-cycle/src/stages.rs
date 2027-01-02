//! The loads of a run, then its stages 2 to 5, inside its run cycle: the plan, the gates, the
//! inputs, the work and its execution (MG-REQ-0710.1, MG-REQ-0704, MG-REQ-0754), said to a
//! [`RunProgress`] as they go.

mod again;
mod breaking;
mod examples;
mod lineage;
mod older;
mod referenced;
mod tested;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_contracts::generated::mergus_manifest_v1::OlderInput;
use mergus_contracts::{Diagnostic, Text};
use mergus_load::{RawRead, RunInputs};
use mergus_plan::{Cleared, GateReport, Plan, PlanRequest};
use mergus_project::{Configuration, ReadProject};
use mergus_publish::{PublishTarget, TestPlan};

use crate::compute::{Described, WorkContext, run_inputs, stored, work};
use crate::planning::{
    Basis, Files, Left, blocked, give_raw, joined, not_shared, plan_and_gates, results, schemas,
};
use crate::stored_results::Made;
use crate::{
    Adopted, CycleError, Executed, Loading, Missing, Reuse, Run, RunError, StepEvents, Stop,
    StoredResults, run_loads,
};
use again::Again;
pub use breaking::Accepted;

/// Rows of a table of ops.
pub type Rows = Vec<serde_json::Map<String, serde_json::Value>>;

/// What a run says while it goes: of its plans, its gates, its loads and its steps. A run stops
/// where a method fails: nothing it did is lost, since its finalizer still runs.
pub trait RunProgress: StepEvents {
    /// `plan` was made for the run of `read`; a second plan, made without the results in work that
    /// are damaged, replaces the first (MG-REQ-0707.1).
    fn planned(&mut self, plan: &Plan, read: &ReadProject);

    /// The run goes on with the changes `accepted`, which a person accepted although they break who
    /// reads each table (MG-REQ-0668.2).
    fn accepted(&mut self, accepted: &Accepted);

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

    /// The run committed `loads`, the rows of `loads`.
    ///
    /// # Errors
    ///
    /// Fails when they cannot be journaled.
    fn loaded(&mut self, loads: &Rows) -> Result<(), CycleError>;

    /// The results of the run read what `lineage`, the rows of `lineage`, says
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
    fn note(&mut self, line: &Text) -> Result<(), CycleError>;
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
    /// The configuration of every environment.
    pub every: &'s Configuration,
    /// The models the selection names.
    pub asked: &'s BTreeSet<String>,
    /// What the run reuses from `prod`.
    pub reuse: Option<&'s Reuse<'s>>,
    /// Where the run publishes; `None` when it publishes nothing.
    pub target: Option<&'s PublishTarget>,
    /// The tables whose changes a person accepts, although they break who reads them
    /// (MG-REQ-0668).
    pub accepted: &'s BTreeSet<String>,
}

/// What a run that was not refused did.
#[derive(Debug)]
pub struct Ran {
    /// The plan executed; `None` when raw is not complete, so that nothing was planned
    /// (MG-REQ-0754.2).
    pub plan: Option<Plan>,
    /// How its execution ended.
    pub outcome: Result<Executed, RunError>,
    /// What else its loads found (MG-REQ-0406.2, MG-REQ-0420.2, MG-REQ-0754.1).
    pub diagnostics: Vec<Diagnostic>,
    /// The rows of its loads (MG-REQ-1102.2).
    pub loads: Rows,
    /// The tables that raw lacks to be complete (MG-REQ-0754.3).
    pub missing: Vec<Missing>,
    /// The tables whose rows are of an earlier load than the others that each published model
    /// comes from (MG-REQ-0755.3).
    pub older: BTreeMap<String, Vec<OlderInput>>,
    /// The result file of each model the tests name (MG-REQ-0803.4).
    pub named: BTreeMap<String, PathBuf>,
    /// The tables whose changes a person accepted (MG-REQ-0668).
    pub accepted: BTreeSet<String>,
}

/// The run of `request`: loads what `loading` says, whatever its models are (MG-REQ-0756.1), and,
/// once raw is complete, plans the models from that version of it and computes them
/// (MG-REQ-0754.4). In an environment other than `prod`, a plan that would write a table of the
/// current `prod` manifest stops before stage 5 (MG-REQ-1202.2).
///
/// # Errors
///
/// Stops with the diagnostics of stages 2 to 4, when no model was computed.
pub fn run_stages<P: RunProgress>(
    stage: &Stage<'_, '_>,
    request: &PlanRequest,
    loading: &Loading<'_>,
    progress: &mut P,
) -> Result<Ran, Stop> {
    let Stage { context, read, .. } = *stage;
    let project = (read, stage.every);
    let loaded = run_loads(context, stage.cycle, project, loading, progress)?;
    let mut ran = Ran {
        plan: None,
        outcome: Ok(Executed::Cancelled),
        diagnostics: loaded.diagnostics,
        loads: loaded.rows,
        missing: loaded.missing,
        older: BTreeMap::new(),
        named: BTreeMap::new(),
        accepted: BTreeSet::new(),
    };
    if let Some(ended) = loaded.ended {
        ran.outcome = ended;
        return Ok(ran);
    }
    match computed(stage, request, &loaded.direct, progress) {
        Ok(ended) => {
            (ran.plan, ran.outcome) = (Some(ended.plan), ended.outcome);
            (ran.named, ran.older) = (ended.named, ended.older);
            ran.accepted = ended.accepted;
            Ok(ran)
        }
        // The loads stay: why the models were not computed is told with what they found.
        Err(Stop::Refused(mut diagnostics)) => {
            diagnostics.extend(ran.diagnostics);
            Err(diagnostics.into())
        }
        Err(stop) => Err(stop),
    }
}

/// Stages 2 to 5 of the run of `request`, from the last complete raw and the tokens `direct` of
/// the tables that are read in place.
fn computed<P: RunProgress>(
    stage: &Stage<'_, '_>,
    request: &PlanRequest,
    direct: &BTreeMap<String, String>,
    progress: &mut P,
) -> Result<Ended, Stop> {
    let Stage { context, read, .. } = *stage;
    let mut basis = Basis::new(request.clone(), stage.cycle.found().clone());
    if let Some(reuse) = stage.reuse {
        reuse.give(&mut basis.request);
    }
    let store = stored::of_project(&context.ports, context.database, read)?;
    let from = (&store, direct);
    let (first, cleared, raw, accepted) = checked(stage, from, &mut basis, progress)?;
    let tests = tested::of_run(stage)?;
    let of_first = tested::of_plan(stage, &tests, &first);
    let left = results(
        (stage, &store),
        (&basis.request, &first, &of_first),
        &Left::default(),
    )?;
    let inputs = run_inputs(context, read, &first, raw.version.as_ref())?;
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
    let mut ended = stage5(stage, basis, ready, progress)?;
    ended.accepted = accepted;
    ended.older = raw
        .complete
        .map(|complete| older::of_published(read, &complete.older))
        .unwrap_or_default();
    Ok(ended)
}

/// Says each of `lines`.
fn say<P: RunProgress>(progress: &mut P, lines: &[Text]) -> Result<(), CycleError> {
    lines.iter().try_for_each(|line| progress.note(line))
}

/// Stages 3 and 4: the first plan of `basis`, given the raw tokens of the last complete raw, and
/// `direct`, the proof that it passed the gates, and that raw.
fn checked<P: RunProgress>(
    stage: &Stage<'_, '_>,
    (store, direct): (&StoredResults<'_>, &BTreeMap<String, String>),
    basis: &mut Basis,
    progress: &mut P,
) -> Result<(Plan, Cleared, RawRead, BTreeSet<String>), Stop> {
    let (ports, read) = (&stage.context.ports, stage.read);
    // Why the tokens of raw, or the stored intermediates, cannot be read is said once the gates
    // passed: a gate can name the cause.
    let (raw, mut unread) = give_raw(ports, read, &mut basis.request)?;
    for (table, token) in &mut basis.request.versions {
        if let Some(own) = direct.get(&table.to_lowercase()) {
            *token = Some(own.clone());
        }
    }
    let mut made = Made::default();
    if unread.is_none() {
        match store.stored() {
            Ok(found) => {
                basis.request.stored = found.fingerprints();
                made = found;
            }
            Err(failure) => unread = Some(refused(failure.into())?),
        }
    }
    let publishes = |plan: &Plan| tested::publishes(stage, plan);
    let (plan, (), gates) = plan_and_gates(ports, read, (basis, publishes), |plan| {
        progress.planned(plan, read);
        not_shared(stage.reuse, ports.env, plan)
    })?;
    progress.gated(&gates);
    let cleared = gates.clear().map_err(|found| blocked(found.errors()))?;
    if let Some(unread) = unread {
        return Err(unread);
    }
    let accepted = breaking::accepted(stage, &plan, &made)?;
    if !accepted.is_empty() {
        progress.accepted(&accepted);
    }
    Ok((plan, cleared, raw, breaking::tables(&accepted)))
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
    /// The results that the store holds (MG-REQ-0531).
    store: StoredResults<'w>,
    /// The result of each model it reads and leaves out (MG-REQ-0717.1).
    left: Left,
    /// The tests of the run.
    tests: TestPlan,
}

/// How stage 5 of a run ended.
struct Ended {
    /// The plan it executed.
    plan: Plan,
    outcome: Result<Executed, RunError>,
    /// The result file of each model its tests name, or that its publication writes from the store.
    named: Files,
    /// The tables whose rows are of an earlier load than the others, by published model.
    older: BTreeMap<String, Vec<OlderInput>>,
    /// The tables whose changes a person accepted.
    accepted: BTreeSet<String>,
}

/// Stage 5: executes the first plan, or the one made again without the results in work that are
/// damaged (MG-REQ-0707.1), each reused model that a computed step reads read pinned from `prod`
/// (MG-REQ-1203.2).
fn stage5<'w, 'a: 'w, P: RunProgress>(
    stage: &Stage<'_, 'a>,
    mut basis: Basis,
    ready: Ready<'_, 'w>,
    progress: &mut P,
) -> Result<Ended, Stop> {
    let Stage { context, read, .. } = *stage;
    let (cleared, inputs, tests) = (ready.cleared, ready.inputs, ready.tests);
    let mut again = Again {
        stage,
        store: &ready.store,
        basis: &mut basis,
        tests: &tests,
        progress,
    };
    let (plan, left) = again.whole((ready.first, ready.left))?;
    let tests = tested::of_plan(stage, &tests, &plan);
    let named = tests.named(&plan);
    // What its publication writes from the store is read as what its tests name is.
    let held = tested::held(stage, &plan, &basis.request);
    let read_too = (&named, &held);
    let adopted = with_results(
        stage,
        (&plan, &basis.request),
        read_too,
        (&ready.store, left),
    )?;
    let adopted = adopted.with_pinned(referenced::files(stage, inputs, &named)?);
    let of_stage5 = tested::of_stage5(stage, &plan, &tests)?;
    let adopted = adopted.with_tests(&of_stage5);
    let columns = lineage::Columns::of(&ready.described);
    progress.executing(&plan)?;
    say(progress, &joined(read, stage.asked, &plan))?;
    let work = ready.described.of_plan(context, &plan, inputs);
    let (outcome, computed) = lineage::executed(stage, (&adopted, cleared), work, progress)?;
    let ended = matches!(outcome, Ok(Executed::Finished { .. }));
    let written = lineage::written(read, &plan, &computed, ended);
    let parser = context.ports.sql_parser;
    progress.read(&lineage::of_models(parser, (read, &columns), &written)?)?;
    let named = tested::files(stage, &adopted, &named.union(&held).cloned().collect());
    Ok(Ended {
        plan,
        outcome,
        named,
        older: BTreeMap::new(),
        accepted: BTreeSet::new(),
    })
}

/// `plan`, made of `request`, adopted by the run cycle (MG-REQ-0707.2) with the results that are
/// not in work: those of `prod` (MG-REQ-1203.2) and of the raw `store` that its steps read or
/// that are in `named` or `held`, and those of the models it leaves out, `left`.
fn with_results<'p>(
    stage: &Stage<'_, '_>,
    (plan, request): (&'p Plan, &PlanRequest),
    (named, held): (&BTreeSet<String>, &BTreeSet<String>),
    (store, left): (&StoredResults<'_>, Left),
) -> Result<Adopted<'p>, Stop> {
    let scratch = stage.cycle.scratch();
    let mut adopted = stage.cycle.adopt(plan)?;
    if let Some(reuse) = stage.reuse {
        adopted = adopted.with_pinned(reuse.pinned(stage.context, (plan, named), scratch)?);
    }
    let adopted = stored::given(
        store,
        (request, &named.union(held).cloned().collect()),
        adopted,
        scratch,
    )?;
    Ok(adopted.with_pinned(left.files))
}
