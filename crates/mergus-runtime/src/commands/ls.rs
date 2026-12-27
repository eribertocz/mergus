//! `mergus ls [<selection>]` and `mergus ls --parameters` (MG-REQ-1305, MG-REQ-0698).

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, DeclaredParameter, SelectedModel,
};
use mergus_contracts::{Diagnostic, canonical_json};
use mergus_cycle::{MERGUS, Selected, selected};
use mergus_project::{RUN_PARAMETERS, ReadProject};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Whole};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::table::{EXCLUDE, PARAMETERS, SELECTION};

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
        output.outcome(Outcome::Result(Box::new(CommandResult {
            parameters: Some(declared_parameters(&view.read)),
            ..no_result()
        })))?;
        return Ok(warnings);
    }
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

/// Every parameter a step of `read` may use: those of a run, then those it declares, by name.
fn declared_parameters(read: &ReadProject) -> Vec<DeclaredParameter> {
    let read_by = |name: &str| {
        let models = read.models.iter();
        let readers = models.filter(|model| model.parameters.iter().any(|it| it == name));
        let mut names: Vec<String> = readers.map(|model| model.options.name.clone()).collect();
        names.sort_unstable();
        names
    };
    let run = RUN_PARAMETERS.iter().map(|run| DeclaredParameter {
        name: run.name.to_owned(),
        r#type: run.data_type.to_string(),
        origin: MERGUS.to_owned(),
        read_by: read_by(run.name),
        value: None,
        description: Some(run.description().to_string()),
    });
    let own = read
        .configuration
        .parameters
        .iter()
        .map(|(name, found)| DeclaredParameter {
            name: name.to_owned(),
            r#type: found.data_type.to_string(),
            origin: found.origin.to_string(),
            read_by: read_by(name),
            value: Some(canonical_json(&found.json)),
            description: None,
        });
    run.chain(own).collect()
}
