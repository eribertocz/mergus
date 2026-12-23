//! The first part of stage 5: the extractions, and the plan made once more with what they left
//! (MG-REQ-0704.3).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_cycle::{Executed, RunError, needed_results};
use mergus_load::RunInputs;
use mergus_plan::{Cleared, Plan, PlanRequest};
use mergus_publish::TestPlan;

use super::of_run;
use super::stages::{Asked, StageContext, plan, tokens};
use super::tested::Publishing;
use super::upstream::{self, Files, Left};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::Output;

/// The plan a run ended with, how, and the result file of each model its tests name; or the
/// diagnostics that stopped it once its extractions were done.
pub(super) type Ended = Result<(Plan, Result<Executed, RunError>, Files), Vec<Diagnostic>>;

/// A plan and the results of the models it leaves out, or the diagnostics that stop the run.
type Made = Result<(Plan, Left), Vec<Diagnostic>>;

/// What the plan made after the extractions is made of: the proof that the first one passed the
/// gates, the inputs, and the tests of the run with where it publishes.
pub(super) type Again<'r, 'w> = (&'r Cleared, &'r RunInputs<'w>, &'r TestPlan, Publishing<'r>);

/// Runs the extractions, and returns the plan to execute with the result of each model it
/// leaves out: `first` when nothing was extracted, else one made with the raw tokens they left;
/// or how the run ended there.
pub(super) fn extracted(
    stage: StageContext<'_, '_>,
    whole: Asked<'_>,
    request: &mut PlanRequest,
    (first, left): (Plan, Left),
    (cleared, inputs, tests, publishing): Again<'_, '_>,
    output: &mut Output<'_>,
) -> Result<Result<(Plan, Left), Box<Ended>>, CliError> {
    let extracts = !inputs.extractions().is_empty();
    let stopped = |ended| Ok(Err(Box::new(Ok((first.clone(), ended, Files::new())))));
    match stage.1.extract(cleared, inputs.extractions()) {
        Ok(None) => {}
        Ok(Some(ended)) => return stopped(Ok(ended)),
        Err(error) => return stopped(Err(error)),
    }
    let made = if extracts {
        plan_again(stage, whole, (request, &left), &(tests, publishing), output)?
    } else {
        Ok((first, left))
    };
    let whole = match made {
        Ok(made) => whole_results(stage, whole, (request, made), &(tests, publishing), output)?,
        Err(diagnostics) => Err(diagnostics),
    };
    Ok(whole.map_err(|diagnostics| Box::new(Err(diagnostics))))
}

/// The plan `made`, once every result kept in work that its computed steps, the tests or the
/// publication read was checked: one whose rows do not match its checksum is deleted and the
/// plan made again, which computes its model (MG-REQ-0707.1). Or the diagnostics that stop the
/// run.
fn whole_results(
    stage: StageContext<'_, '_>,
    whole: Asked<'_>,
    (request, made): (&mut PlanRequest, (Plan, Left)),
    tested: &(&TestPlan, Publishing<'_>),
    output: &mut Output<'_>,
) -> Result<Made, CliError> {
    let ((mut plan, mut left), (tests, publishing)) = (made, tested);
    let mut checked = BTreeSet::new();
    loop {
        let mut needed = needed_results(&plan);
        needed.extend(publishing.of_plan(tests, &plan).named(&plan));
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
        (plan, left) = match plan_again(stage, whole, (request, &left), tested, output)? {
            Ok(again) => again,
            Err(diagnostics) => return Ok(Err(diagnostics)),
        };
    }
}

/// The plan of `request` with the raw tokens the extractions left, and the result of each model
/// it reads and leaves out, of the fingerprint it has now (MG-REQ-0711.2, MG-REQ-0717.1): one
/// `left` holds may be old; its tests are those of `tests`. Or the diagnostics that stop the run.
fn plan_again(
    stage: StageContext<'_, '_>,
    whole: Asked<'_>,
    (request, left): (&mut PlanRequest, &Left),
    (tests, publishing): &(&TestPlan, Publishing<'_>),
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
    let tests = publishing.of_plan(tests, &plan);
    let now = upstream::results(stage, whole, (request, &plan, &tests), left)?;
    Ok(now.map(|left| (plan, left)))
}
