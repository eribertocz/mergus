//! Stages 2 to 5 of a run inside its run cycle: the plan, the gates, the inputs, the work and
//! its execution (MG-REQ-0710.1, MG-REQ-0704).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Cleared, Plan, PlanError, PlanRequest};
use mergus_runtime::{
    Executed, Intermediates, ReadProject, Run, RunError, RunInputs, needed_results, plan_project,
};

use super::reuse::{Reuse, adopt};
use super::upstream::Left;
use super::{finish, gates, of_run, stored, upstream};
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
use crate::publication::Publishing;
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
pub(super) type StageContext<'s, 'a> = (&'s Context<'a>, &'s Run<'a>, Option<&'s Reuse<'s>>);

/// The project of a run, how it was read, and the models its selection names.
pub(super) type Asked<'s> = (&'s Project, &'s ReadProject, &'s BTreeSet<String>);

/// Stages 2 to 5 inside the run cycle of `stage`, which the caller finishes. The first plan,
/// made with the raw tokens of the last loads, says what to check and to extract; the one
/// executed is made after the extractions (MG-REQ-0704.3). In an environment other than
/// `prod`, a plan that would write a table of the current `prod` manifest stops before stage 5
/// (MG-REQ-1202.2).
pub(super) fn stages(
    stage: StageContext<'_, '_>,
    (project, read, asked): Asked<'_>,
    request: &PlanRequest,
    publishing: Publishing<'_>,
    output: &mut Output<'_>,
) -> Result<Staged, CliError> {
    let context = stage.0;
    let mut request = request.clone();
    request
        .available
        .extend(stage.1.available().iter().cloned());
    environment::prepare_own_raw(context.ports, &read.root)?;
    let store = match stored::of_project(context, read)? {
        Ok(store) => store,
        Err(diagnostic) => return Ok(Staged::Refused(vec![diagnostic])),
    };
    let checked = checked(stage, project, (read, store.as_ref()), &mut request, output)?;
    let (plan, cleared) = match checked {
        Ok(checked) => checked,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let made = (&request, &plan);
    let none = Left::default();
    let left = match upstream::results(stage, (project, read, asked), made, &none)? {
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
        publishing,
    };
    let ended = stage5(stage, (project, read, asked), request, ready, output)?;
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
        Ok((plan, outcome)) => Staged::Ran(Box::new(plan), outcome, held, loads),
        Err(mut diagnostics) => {
            diagnostics.extend(held);
            Staged::Refused(diagnostics)
        }
    })
}

/// Stages 3 and 4: the first plan of `request`, given the raw tokens of the last loads, and
/// the proof that it passed the gates; or the diagnostics that refuse it.
fn checked(
    (context, _, reuse): StageContext<'_, '_>,
    project: &Project,
    (read, store): (&ReadProject, Option<&Intermediates<'_>>),
    request: &mut PlanRequest,
    output: &mut Output<'_>,
) -> Result<Result<(Plan, Cleared), Vec<Diagnostic>>, CliError> {
    // Why the tokens of the last loads, or the stored intermediates, cannot be read is said
    // once the gates passed: a gate can name the cause.
    let mut unread = match tokens(context.ports, read)? {
        Ok(last) => {
            request.versions = last;
            None
        }
        Err(diagnostic) => {
            request.versions = unknown(read);
            Some(diagnostic)
        }
    };
    if let (Some(store), None) = (store, &unread) {
        match store.stored() {
            Ok(found) => request.stored = found,
            Err(failure) => unread = Some(stored::of_failure(failure)?),
        }
    }
    let plan = match plan(project, read, request, output)? {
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
    publishing: Publishing<'w>,
}

/// The plan a run ended with, and how; or the diagnostics that stopped it once its extractions
/// were done.
type Ended = Result<(Plan, Result<Executed, RunError>), Vec<Diagnostic>>;

/// Stage 5: runs the extractions, makes the plan once more with the raw tokens they left, and
/// executes that plan (MG-REQ-0704.3), each reused model that a computed step reads read
/// pinned from `prod` (MG-REQ-1203.2). A run whose extractions did not all end has the first
/// plan, and executes nothing of it.
fn stage5<'w, 'a: 'w>(
    (context, cycle, reuse): StageContext<'_, 'a>,
    whole: Asked<'_>,
    mut request: PlanRequest,
    ready: Ready<'_, 'w>,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    let (project, read, asked) = whole;
    let (cleared, inputs, store) = (ready.cleared, ready.inputs, ready.store);
    let (first, described, left) = (ready.first, ready.described, ready.left);
    let stage = (context, cycle, reuse);
    let extracts = !inputs.extractions().is_empty();
    match cycle.extract(cleared, inputs.extractions()) {
        Ok(None) => {}
        Ok(Some(ended)) => return Ok(Ok((first, Ok(ended)))),
        Err(error) => return Ok(Ok((first, Err(error)))),
    }
    let made = if extracts {
        plan_again(stage, whole, &mut request, &left, output)?
    } else {
        Ok((first, left))
    };
    let publishing = ready.publishing;
    let (plan, left) = match whole_results(stage, whole, &mut request, (made, publishing), output)?
    {
        Ok(checked) => checked,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let adopted = match adopt(context, cycle, reuse, &plan)? {
        Ok(adopted) => stored::given(store.as_ref(), &request, adopted, cycle.scratch())?,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let adopted = match adopted {
        Ok(adopted) => adopted.with_pinned(left.files),
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    output.plan_ready(steps(&plan))?;
    output.report(&upstream::joined(project, asked, &plan))?;
    output.report(&lines(&described.numbered))?;
    let mut work = described.of_plan(context, &plan, inputs);
    if let Some(store) = store {
        work.models = store.storing(&plan, work.models);
    }
    let engines = engines(read);
    let mut events = Events::new(output, &engines);
    let outcome = cycle.execute_with_events(&adopted, cleared, &mut work, &mut events);
    events.end()?;
    drop(work);
    Ok(Ok((plan, outcome)))
}

/// A plan and the results of the models it leaves out, or the diagnostics that stop the run.
type Made = Result<(Plan, Left), Vec<Diagnostic>>;

/// The plan `made`, once every result kept in work that its computed steps, the
/// tests or the publication read was checked: one whose rows do not match its checksum is deleted
/// and the plan made again, which computes its model (MG-REQ-0707.1). Or the diagnostics that
/// stop the run.
fn whole_results(
    stage: StageContext<'_, '_>,
    whole: Asked<'_>,
    request: &mut PlanRequest,
    (made, publishing): (Made, Publishing<'_>),
    output: &mut Output<'_>,
) -> Result<Made, CliError> {
    let (mut plan, mut left) = match made {
        Ok(made) => made,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let mut checked = BTreeSet::new();
    loop {
        let needed = needed_results(&plan);
        let mut read = publishing.reads(stage.0.ports, whole.1, &plan);
        let steps = plan.document().steps.iter();
        let results = steps
            .filter(|step| step.action == StepAction::Skip)
            .map(|step| (&step.model, &step.fingerprint))
            .chain(&left.kept)
            .filter(|(model, _)| needed.contains(*model));
        read.extend(results.map(|(_, fingerprint)| fingerprint.clone()));
        read.retain(|fingerprint| checked.insert(fingerprint.clone()));
        let damaged = match stage.1.verify(&read) {
            Ok(damaged) => damaged,
            Err(error) => return Ok(Err(vec![of_run(&error)?])),
        };
        if damaged.is_empty() {
            return Ok(Ok((plan, left)));
        }
        request
            .available
            .retain(|fingerprint| !damaged.contains(fingerprint));
        (plan, left) = match plan_again(stage, whole, request, &left, output)? {
            Ok(again) => again,
            Err(diagnostics) => return Ok(Err(diagnostics)),
        };
    }
}

/// The plan of `request` with the raw tokens the extractions left, and the result of each model
/// it reads and leaves out, of the fingerprint it has now (MG-REQ-0711.2, MG-REQ-0717.1): one
/// `left` holds may be old. Or the diagnostics that stop the run.
fn plan_again(
    stage: StageContext<'_, '_>,
    whole: Asked<'_>,
    request: &mut PlanRequest,
    left: &Left,
    output: &mut Output<'_>,
) -> Result<Made, CliError> {
    let (project, read, _) = whole;
    request.versions = match tokens(stage.0.ports, read)? {
        Ok(tokens) => tokens,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    let plan = match plan(project, read, request, output)? {
        Ok(plan) => plan,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let now = upstream::results(stage, whole, (request, &plan), left)?;
    Ok(now.map(|left| (plan, left)))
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

/// No version of any raw table of `read`, for the plan of a run that stops at stage 4 because
/// they cannot be read; it executes nothing.
pub(super) fn unknown(read: &ReadProject) -> Tokens {
    inputs(read)
        .filter(|input| is_raw(input))
        .map(|input| (input.clone(), None))
        .collect()
}

/// Stage 3: the plan of `request`, kept for the run report (MG-REQ-1106.3), or the
/// diagnostics of a refresh that cannot be planned.
fn plan(
    project: &Project,
    read: &ReadProject,
    request: &PlanRequest,
    output: &mut Output<'_>,
) -> Result<Result<Plan, Vec<Diagnostic>>, CliError> {
    match plan_project(read, request, &BTreeSet::new()) {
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
