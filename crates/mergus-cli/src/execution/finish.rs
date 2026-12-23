//! How a run ends: its exit code and diagnostics (MG-REQ-0709.2, MG-REQ-0719.3).

use mergus_cycle::{Executed, RunReport};
use mergus_ops::{CANCELLED, NO_GOLD};
use mergus_plan::Plan;

use crate::error::CliError;
use crate::exit;
use crate::output::Output;
use crate::publication::{self, Stage6};
use mergus_contracts::Diagnostic;

/// The exit code and the diagnostics of the run `report` of `plan`, ended by `stage6` when
/// it ran, after its human summary, which names the manifest published (MG-REQ-0719.3); the
/// finalizer's failures are warnings after the run's own error (MG-REQ-0709.2), and after them
/// the warnings `held` of the columns the PII detector held (MG-REQ-0406.2) and of very late
/// rows (MG-REQ-0420.2). Why nothing was published goes to the run report (MG-REQ-1106.2).
pub(super) fn ended(
    report: &RunReport,
    plan: &Plan,
    (stage6, held): (Option<Stage6>, Vec<Diagnostic>),
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let (code, mut diagnostics) = match (&report.outcome, stage6) {
        (Ok(Executed::Finished { .. }), None) => {
            output.planned(|planned| planned.not_published = Some(NO_GOLD.to_owned()));
            output.report(&publication::summary(plan, None))?;
            (exit::SUCCESS, Vec::new())
        }
        (Ok(Executed::Finished { .. }), Some(Stage6::Withheld(warning))) => {
            output.planned(|planned| planned.not_published = Some(warning.code.to_owned()));
            output.report(&publication::summary(plan, None))?;
            (exit::SUCCESS, vec![*warning])
        }
        (
            Ok(Executed::Finished { .. }),
            Some(Stage6::Published {
                manifest_id,
                warnings,
            }),
        ) => {
            output.report(&publication::summary(plan, Some(&manifest_id)))?;
            (exit::SUCCESS, warnings)
        }
        (Ok(_), Some(Stage6::Failed(diagnostics))) => {
            let code = diagnostics.first().map(|first| first.code.to_owned());
            output.planned(|planned| planned.not_published = code);
            (exit::SUCCESS, diagnostics)
        }
        (Ok(Executed::Cancelled), _) | (Ok(_), Some(Stage6::Cancelled)) => {
            output.planned(|planned| planned.not_published = Some(CANCELLED.to_owned()));
            output.report("run cancelled; nothing was published\n")?;
            (exit::CANCELLED, Vec::new())
        }
        (Err(error), _) => (exit::SUCCESS, vec![error.diagnostic()?]),
    };
    for error in &report.warnings {
        diagnostics.push(Diagnostic {
            warning: true,
            ..error.diagnostic()?
        });
    }
    diagnostics.extend(held);
    Ok((code, diagnostics))
}
