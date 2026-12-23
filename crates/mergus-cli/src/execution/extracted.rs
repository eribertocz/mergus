//! The first part of stage 5: the extractions, and the plan made once more with what they left
//! (MG-REQ-0704.3).

use mergus_cycle::{Executed, RunError};
use mergus_load::RunInputs;
use mergus_plan::{Cleared, Plan, PlanRequest};
use mergus_publish::TestPlan;

use super::stages::{Asked, StageContext, plan, tokens};
use super::tested::Publishing;
use super::upstream::{self, Left};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::Output;

/// The plan a run ended with, how, and the result file of each model its tests name; or the
/// diagnostics that stopped it once its extractions were done.
pub(super) type Ended = Result<(Plan, Result<Executed, RunError>, Left), Vec<Diagnostic>>;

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
    let stopped = |ended| Ok(Err(Box::new(Ok((first.clone(), ended, Left::new())))));
    match stage.1.extract(cleared, inputs.extractions()) {
        Ok(None) => {}
        Ok(Some(ended)) => return stopped(Ok(ended)),
        Err(error) => return stopped(Err(error)),
    }
    if !extracts {
        return Ok(Ok((first, left)));
    }
    let again = plan_again(stage, whole, (request, &left), &(tests, publishing), output)?;
    Ok(again.map_err(|diagnostics| Box::new(Err(diagnostics))))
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
) -> Result<Result<(Plan, Left), Vec<Diagnostic>>, CliError> {
    let (project, read, _) = whole;
    request.versions = match tokens(stage.0.ports, read)? {
        Ok(tokens) => tokens,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    let plan = match plan(project, read, request, stage.1, output)? {
        Ok(plan) => plan,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let tests = publishing.of_plan(tests, &plan);
    let now = upstream::results(stage, whole, (request, &plan, &tests), left)?;
    Ok(now.map(|left| (plan, left)))
}
