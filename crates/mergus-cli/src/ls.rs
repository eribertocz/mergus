//! `mergus ls [<selection>]` and `mergus ls --parameters` (MG-REQ-1305, MG-REQ-0698).

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{CommandResult, SelectedModel};
use mergus_cycle::{Selected, selected};

use crate::args::Invocation;
use crate::commands::{EXCLUDE, PARAMETERS, SELECTION};
use crate::halt::Halt;
use crate::models::{self, Whole};
use crate::output::{Output, no_result};
use crate::parameters;
use crate::run::Ports;

/// Lists every selected model and why, or with `--parameters` every parameter a step may use,
/// with its value for the selected environment and the models that read it. Without the project's
/// Python, the `.py` models that read one are not known, which `MG-0719` says.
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
    if invocation.flag(PARAMETERS) {
        let declared = parameters::declared_parameters(&view.read);
        output.report(&parameters::text(&declared))?;
        output.set_result(parameters::result(declared));
        return Ok(warnings);
    }
    let words = invocation.values(SELECTION);
    let excluded = invocation.value(EXCLUDE);
    let selected = match selected(&ports.cycle(), &view, &words, excluded).map_err(Halt::from) {
        Err(Halt::Refused(problems)) => return Err([warnings, problems].concat().into()),
        selected => selected?,
    };
    output.set_result(listed(&selected));
    output.report(&listing(&selected))?;
    Ok(warnings)
}

/// The text `mergus ls` prints: one line per selected model, `<model>: <reasons>`.
fn listing(selected: &Selected) -> String {
    selected
        .iter()
        .map(|(name, reasons)| {
            let reasons: Vec<&str> = reasons.iter().map(String::as_str).collect();
            format!("{name}: {}\n", reasons.join("; "))
        })
        .collect()
}

/// What `mergus ls` prints, as data (MG-REQ-0265).
fn listed(selected: &Selected) -> CommandResult {
    let models = selected.iter().map(|(name, reasons)| SelectedModel {
        name: name.clone(),
        reasons: reasons.iter().cloned().collect(),
    });
    CommandResult {
        models: Some(models.collect()),
        ..no_result()
    }
}
