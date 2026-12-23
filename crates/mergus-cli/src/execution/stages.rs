//! Stages 2 to 5 of a run inside its run cycle: the plan, the gates, the inputs, the work and
//! its execution (MG-REQ-0710.1, MG-REQ-0704).

use std::collections::BTreeSet;

use mergus_cycle::{Adopted, Executed, Found, Intermediates, Run, RunError, Work, plan_project};
use mergus_load::RunInputs;
use mergus_plan::{Cleared, Plan, PlanError, PlanRequest};
use mergus_project::ReadProject;
use mergus_publish::TestPlan;

use super::extracted::{Ended, extracted};
use super::reuse::{Reuse, adopt};
use super::tested::{self, Publishing};
use super::upstream::{Files, Left};
use super::{finish, gates, lineage, stored, upstream};
use crate::detector;
use crate::diagnostic::Diagnostic;
use crate::environment;
use crate::error::CliError;
use crate::inputs::{Tokens, raw_tokens, run_inputs};
use crate::models::Project;
use crate::numbering::lines;
use crate::output::Output;
use crate::pii;
use crate::planning::{refresh_diagnostics, steps};
use crate::run::Ports;
use crate::run_report;
use crate::step_events::{Events, engines};
use crate::work::{Context, Described, is_raw, work};

/// The `ops.loads` rows of the loads of a run.
pub(super) type Loads = Vec<serde_json::Map<String, serde_json::Value>>;

/// How stages 2 to 5 ended.
pub(super) enum Staged {
    /// The run was refused, with these diagnostics: by stages 2 to 4, when nothing was
    /// executed, or once its sources were extracted, before any segment.
    Refused(Vec<Diagnostic>),
    /// Stage 5 ran a plan.
    Ran(Box<Ran>),
}

/// What stage 5 did.
pub(super) struct Ran {
    pub(super) plan: Plan,
    pub(super) outcome: Result<Executed, RunError>,
    /// The warnings of the columns the PII detector held (MG-REQ-0406.2) and of very late rows
    /// (MG-REQ-0420.2).
    pub(super) warned: Vec<Diagnostic>,
    /// The `ops.loads` rows of its loads (MG-REQ-1102.2).
    pub(super) loads: Loads,
    /// The result file of each model the tests name (MG-REQ-0803.4).
    pub(super) named: Files,
}

/// The context of stages 2 to 5: the run's work context, its cycle, which the caller
/// finishes, and what it reuses from `prod`.
pub(super) type StageContext<'s, 'a> = (&'s Context<'a>, &'s Run<'a>, Option<&'s Reuse<'s>>);

/// The project of a run, how it was read, and the models its selection names.
pub(super) type Asked<'s> = (&'s Project, &'s ReadProject, &'s BTreeSet<String>);

/// What the plans of a run are made of.
pub(super) struct Basis {
    /// Its available results are the proved ones of `found`.
    pub(super) request: PlanRequest,
    /// The results in work that a plan may take.
    found: Found,
}

impl Basis {
    /// That of `request` and of the results `cycle` found when it started.
    fn new(request: &PlanRequest, cycle: &Run<'_>) -> Self {
        let (mut request, found) = (request.clone(), cycle.found().clone());
        request.available.extend(found.proved.iter().cloned());
        Self { request, found }
    }

    /// Takes the results `damaged`, whose rows are not those of their checksum, from every later
    /// plan (MG-REQ-0707.1).
    pub(super) fn drop_damaged(&mut self, damaged: &BTreeSet<String>) {
        let found = &mut self.found;
        let available = &mut self.request.available;
        for results in [available, &mut found.proved, &mut found.unproved] {
            results.retain(|fingerprint| !damaged.contains(fingerprint));
        }
    }
}

/// Stages 2 to 5 inside the run cycle of `stage`, which the caller finishes. The first plan,
/// made with the raw tokens of the last loads, says what to check and to extract; the one
/// executed is made after the extractions (MG-REQ-0704.3). In an environment other than
/// `prod`, a plan that would write a table of the current `prod` manifest stops before stage 5
/// (MG-REQ-1202.2).
pub(super) fn stages(
    stage: StageContext<'_, '_>,
    (project, read, asked): Asked<'_>,
    (request, publishing): (&PlanRequest, Publishing<'_>),
    output: &mut Output<'_>,
) -> Result<Staged, CliError> {
    let (context, mut basis) = (stage.0, Basis::new(request, stage.1));
    environment::prepare_own_raw(context.ports, &read.root)?;
    let store = match stored::of_project(context, read)? {
        Ok(store) => store,
        Err(diagnostic) => return Ok(Staged::Refused(vec![diagnostic])),
    };
    let sources = (project, read, store.as_ref());
    let checked = checked(stage, sources, (&mut basis, publishing), output)?;
    let (plan, cleared) = match checked {
        Ok(checked) => checked,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let tests = match publishing.tests(context.ports, read) {
        Ok(tests) => tests,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let made = (&basis.request, &plan, &publishing.of_plan(&tests, &plan));
    let left = match upstream::results(stage, (project, read, asked), made, &Left::default())? {
        Ok(left) => left,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let inputs = match run_inputs(context, read, &plan)? {
        Ok(inputs) => inputs,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let schemas = upstream::schemas(context.ports.files, &left)?;
    let described = match work(context, read, &plan, &inputs, schemas)? {
        Ok(described) => described,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let ready = Ready {
        first: plan,
        cleared: &cleared,
        inputs: &inputs,
        described,
        store,
        left,
        tests,
        publishing,
    };
    let ended = stage5(stage, (project, read, asked), basis, ready, output)?;
    staged(&inputs, ended, output)
}

/// What the run of `ended` did, once the loads and what the detector says of `inputs` are
/// reported.
fn staged(
    inputs: &RunInputs<'_>,
    ended: Ended,
    output: &mut Output<'_>,
) -> Result<Staged, CliError> {
    let loads = finish::journal_loads(output, inputs)?;
    let (lines, late) = detector::loads(&inputs.reported());
    output.report(&lines)?;
    let (passed, mut held) = detector::report(&inputs.detected());
    output.report(&passed)?;
    held.extend(late);
    Ok(match ended {
        Ok((plan, outcome, named)) => {
            let warned = held;
            Staged::Ran(Box::new(Ran {
                plan,
                outcome,
                warned,
                loads,
                named,
            }))
        }
        Err(mut diagnostics) => {
            diagnostics.extend(held);
            Staged::Refused(diagnostics)
        }
    })
}

/// Stages 3 and 4: the first plan of `basis`, given the raw tokens of the last loads, and
/// the proof that it passed the gates; or the diagnostics that refuse it.
fn checked(
    (context, _, reuse): StageContext<'_, '_>,
    (project, read, store): (&Project, &ReadProject, Option<&Intermediates<'_>>),
    (basis, publishing): (&mut Basis, Publishing<'_>),
    output: &mut Output<'_>,
) -> Result<Result<(Plan, Cleared), Vec<Diagnostic>>, CliError> {
    // Why the tokens of the last loads, or the stored intermediates, cannot be read is said
    // once the gates passed: a gate can name the cause.
    let mut unread = match tokens(context.ports, read)? {
        Ok(last) => {
            basis.request.versions = last;
            None
        }
        Err(diagnostic) => {
            basis.request.versions = unknown(read);
            Some(diagnostic)
        }
    };
    if let (Some(store), None) = (store, &unread) {
        match store.stored() {
            Ok(found) => basis.request.stored = found,
            Err(failure) => unread = Some(stored::of_failure(failure)?),
        }
    }
    let plan = match plan((project, read), (basis, publishing), output)? {
        Ok(plan) => plan,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    if let Some(diagnostic) = reuse.and_then(|reuse| reuse.shared_write(context.ports.env, &plan)) {
        return Ok(Err(vec![diagnostic]));
    }
    let pii = match pii::of_read(context.ports.sql_parser, read)? {
        Ok(pii) => pii,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let cleared = match gates::gates(read, &pii, output)? {
        Ok(cleared) => cleared,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    if let Some(diagnostic) = unread {
        return Ok(Err(vec![diagnostic]));
    }
    Ok(Ok((plan, cleared)))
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
    /// The tests of the run, and where it publishes.
    tests: TestPlan,
    publishing: Publishing<'r>,
}

/// Stage 5: runs the extractions, makes the plan once more with the raw tokens they left, and
/// executes that plan (MG-REQ-0704.3), each reused model that a computed step reads read
/// pinned from `prod` (MG-REQ-1203.2). A run whose extractions did not all end has the first
/// plan, and executes nothing of it.
fn stage5<'w, 'a: 'w>(
    (context, cycle, reuse): StageContext<'_, 'a>,
    whole: Asked<'_>,
    mut basis: Basis,
    ready: Ready<'_, 'w>,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    let read = whole.1;
    let (inputs, tests, publishing) = (ready.inputs, ready.tests, ready.publishing);
    let stage = (context, cycle, reuse);
    let first = (ready.first, ready.left);
    let again = (ready.cleared, inputs, &tests, publishing);
    let (plan, left) = match extracted(stage, whole, &mut basis, first, again, output)? {
        Ok(planned) => planned,
        Err(ended) => return Ok(*ended),
    };
    let tests = publishing.of_plan(&tests, &plan);
    let named = tests.named(&plan);
    let results = (ready.store.as_ref(), left);
    let adopted = match with_results(stage, (&plan, &basis.request), &named, results)? {
        Ok(adopted) => adopted,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let of_stage5 = match tested::of_stage5(context, (read, &plan), &tests)? {
        Ok(tests) => tests,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    let adopted = adopted.with_tests(&of_stage5);
    let columns = lineage::Columns::of(&ready.described);
    let numbered = lines(&ready.described.numbered);
    let mut work = ready.described.of_plan(context, &plan, inputs);
    if let Some(store) = ready.store {
        work.models = store.storing(&plan, work.models);
    }
    output.plan_ready(steps(&plan))?;
    output.report(&upstream::joined(whole.0, whole.2, &plan))?;
    output.report(&numbered)?;
    let (outcome, computed) = executed((cycle, read), &adopted, ready.cleared, work, output)?;
    let ended = matches!(outcome, Ok(Executed::Finished { .. }));
    let written = lineage::written(read, &plan, &computed, ended);
    lineage::journal(output, context.ports.sql_parser, (read, &columns), &written)?;
    let named = tested::files(cycle, &adopted, &named);
    Ok(Ok((plan, outcome, named)))
}

/// `plan`, made of `request`, adopted with the results that are not in work: those of `prod`
/// and of the raw `store` that its steps read or that are in `named`, and those of the models it
/// leaves out, `left`; or the diagnostics of one that cannot be read.
fn with_results<'p>(
    (context, cycle, reuse): StageContext<'_, '_>,
    (plan, request): (&'p Plan, &PlanRequest),
    named: &BTreeSet<String>,
    (store, left): (Option<&Intermediates<'_>>, Left),
) -> Result<Result<Adopted<'p>, Vec<Diagnostic>>, CliError> {
    let adopted = match adopt(context, cycle, reuse, (plan, named))? {
        Ok(adopted) => stored::given(store, (request, named), adopted, cycle.scratch())?,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    Ok(adopted
        .map(|adopted| adopted.with_pinned(left.files))
        .map_err(|diagnostic| vec![diagnostic]))
}

/// Runs the steps of the plan `adopted` with `work`, their events written to `output`: how it
/// ended, and the models whose step succeeded.
fn executed(
    (cycle, read): (&Run<'_>, &ReadProject),
    adopted: &Adopted<'_>,
    cleared: &Cleared,
    mut work: Work<'_>,
    output: &mut Output<'_>,
) -> Result<(Result<Executed, RunError>, Vec<String>), CliError> {
    let engines = engines(read);
    let mut events = Events::new(output, &engines);
    let mut computed = lineage::Computed {
        events: &mut events,
        models: Vec::new(),
    };
    let outcome = cycle.execute_with_events(adopted, cleared, &mut work, &mut computed);
    let computed = computed.models;
    events.end()?;
    Ok((outcome, computed))
}

/// The tables the models of `read` read, a table once per model that reads it.
fn inputs(read: &ReadProject) -> impl Iterator<Item = &String> {
    read.models.iter().flat_map(|model| &model.inputs)
}

/// The version of each raw table and seed the models of `read` read, selected or not, as the
/// loads recorded so far leave them (MG-REQ-0711.1), or the diagnostic of why they cannot be
/// read.
pub(super) fn tokens(
    ports: &Ports<'_>,
    read: &ReadProject,
) -> Result<Result<Tokens, Diagnostic>, CliError> {
    let place = (read.root.as_path(), &read.configuration);
    raw_tokens(ports, place, &read.seeds.seeds, inputs(read))
}

/// No version of any raw table of `read`, for a plan that executes nothing: that of a run that
/// stops at stage 4 because they cannot be read, or one made only to know the types of raw.
pub(crate) fn unknown(read: &ReadProject) -> Tokens {
    inputs(read)
        .filter(|input| is_raw(input))
        .map(|input| (input.clone(), None))
        .collect()
}

/// Stage 3: the plan of `basis`, kept for the run report (MG-REQ-1106.3), or the
/// diagnostics of a refresh that cannot be planned.
pub(super) fn plan(
    (project, read): (&Project, &ReadProject),
    (basis, publishing): (&Basis, Publishing<'_>),
    output: &mut Output<'_>,
) -> Result<Result<Plan, Vec<Diagnostic>>, CliError> {
    let publishes = |plan: &Plan| publishing.publishes(plan);
    let made = basis.found.plan(publishes, |available| {
        plan_project(read, &basis.request, available)
    });
    match made {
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
