//! How a run ends: its exit code and diagnostics (MG-REQ-0709.2, MG-REQ-0719.3).

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_cycle::{Executed, RunError};
use mergus_ops::{CANCELLED, NO_GOLD, NOTHING_TO_PUBLISH};
use mergus_plan::Plan;

use super::publication::Stage6;
use crate::Outcome;
use crate::commands::cycle::Ending;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::output::Output;
use mergus_contracts::{Diagnostic, text};

/// The exit code and the diagnostics of the run of `plan` that did `outcome`, ended by `stage6`
/// when it ran, after its human summary, which names the manifest published (MG-REQ-0719.3);
/// after its own error, the warnings `held` of the columns the PII detector held
/// (MG-REQ-0406.2) and of very late rows (MG-REQ-0420.2). Why nothing was published goes to
/// the run report (MG-REQ-1106.2).
pub(super) fn ended(
    outcome: &Result<Executed, RunError>,
    plan: Option<&Plan>,
    (stage6, held): (Option<Stage6>, Vec<Diagnostic>),
    output: &mut Output<'_>,
) -> Result<Ending, CommandError> {
    let (code, mut diagnostics) = match (outcome, stage6) {
        (Ok(Executed::Finished { .. }), None) => {
            output.planned(|planned| planned.not_published = Some(NO_GOLD.to_owned()));
            output.outcome(ran(plan, None))?;
            (exit::SUCCESS, Vec::new())
        }
        (Ok(Executed::Finished { .. }), Some(Stage6::Withheld(warning))) => {
            output.planned(|planned| planned.not_published = Some(warning.code.to_owned()));
            output.outcome(ran(plan, None))?;
            (exit::SUCCESS, vec![*warning])
        }
        (
            Ok(Executed::Finished { .. }),
            Some(Stage6::Published {
                manifest_id,
                warnings,
            }),
        ) => {
            output.outcome(ran(plan, Some(manifest_id)))?;
            (exit::SUCCESS, warnings)
        }
        (Ok(Executed::Finished { .. }), Some(Stage6::Unchanged { warnings })) => {
            output.planned(|planned| planned.not_published = Some(NOTHING_TO_PUBLISH.to_owned()));
            output.outcome(ran(plan, None))?;
            (exit::SUCCESS, warnings)
        }
        (Ok(_), Some(Stage6::Failed(diagnostics))) => {
            let code = diagnostics.first().map(|first| first.code.to_owned());
            output.planned(|planned| planned.not_published = code);
            (exit::SUCCESS, diagnostics)
        }
        (Ok(Executed::Cancelled), _) | (Ok(_), Some(Stage6::Cancelled)) => {
            output.planned(|planned| planned.not_published = Some(CANCELLED.to_owned()));
            output.progress(&text!("runtime-run-cancelled"))?;
            (exit::CANCELLED, Vec::new())
        }
        (Err(error), _) => (exit::SUCCESS, vec![error.diagnostic()?]),
    };
    diagnostics.extend(held);
    Ok((code, diagnostics))
}

/// What a finished run of `plan` made: the manifest it published, or none (MG-REQ-0710.3,
/// MG-REQ-0719.3).
fn ran(plan: Option<&Plan>, manifest_id: Option<String>) -> Outcome {
    let steps = plan.map(|plan| plan.document().steps.as_slice());
    let steps = steps.unwrap_or_default();
    let computed = steps
        .iter()
        .filter(|step| step.action == StepAction::Compute)
        .count();
    Outcome::Ran {
        computed,
        skipped: steps.len() - computed,
        manifest_id,
    }
}
