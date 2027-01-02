//! The examples of the models that a run selects and does not compute again (MG-REQ-0660.2): an
//! example can change while the result of its model stays.

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, StepFailure};

use super::Stage;
use crate::{StepContext, Work};

/// The folder of what they read and give, in the scratch directory of a run.
const TRIED: &str = "tried";

/// Tries the examples of each model that the run of `stage` names and `plan` skips, in its order,
/// before anything is computed.
///
/// # Errors
///
/// Fails with the first model that has one that is not met.
pub(super) fn of_skipped(
    stage: &Stage<'_, '_>,
    plan: &Plan,
    work: &Work<'_>,
) -> Result<(), StepFailure> {
    let steps = plan.document().steps.iter();
    let skipped = steps
        .filter(|step| step.action == StepAction::Skip && stage.asked.contains(&step.model))
        .filter_map(|step| Some((&step.model, work.models.get(&step.model)?)));
    for (model, work) in skipped {
        let scratch = stage.cycle.scratch().join(TRIED).join(model);
        work.try_examples(&StepContext {
            model,
            inputs: &BTreeMap::new(),
            output: &scratch,
            scratch: &scratch,
            cancel: stage.cycle.cancel(),
            raw_snapshot: None,
            session: None,
        })?;
    }
    Ok(())
}
