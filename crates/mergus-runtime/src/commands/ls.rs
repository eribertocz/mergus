//! `mergus ls [<selection>]` (MG-REQ-1305).

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{CommandResult, SelectedModel};
use mergus_cycle::{Selected, selected};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Whole};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::table::{EXCLUDE, SELECTION};

/// Lists every selected model and why.
///
/// # Errors
///
/// Halts with every problem of the project, when the selection is invalid, and when the output
/// cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let Whole { view, warnings } = models::read(ports, output.run_id())?;
    let words = invocation.values(SELECTION);
    let excluded = invocation.value(EXCLUDE);
    let selected = match selected(&ports.cycle(), &view, &words, excluded).map_err(Halt::from) {
        Err(Halt::Refused(problems)) => return Err([warnings, problems].concat().into()),
        selected => selected?,
    };
    output.outcome(Outcome::Result(Box::new(CommandResult {
        models: Some(listed(&selected)),
        ..no_result()
    })))?;
    Ok(warnings)
}

/// Each selected model with its reasons (MG-REQ-0265).
fn listed(selected: &Selected) -> Vec<SelectedModel> {
    let models = selected.iter().map(|(name, reasons)| SelectedModel {
        name: name.clone(),
        reasons: reasons.iter().map(ToString::to_string).collect(),
    });
    models.collect()
}
