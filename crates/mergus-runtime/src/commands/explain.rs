//! `mergus explain <argument>` (MG-REQ-1310, MG-REQ-1352): an error code when the argument is
//! `MG-` and four digits, a model otherwise.

use mergus_contracts::generated::mergus_events_v1::{
    CatalogEntry, CommandResult, EffectiveOption, ExplainedModel, Location, OptionValue,
    OptionValueOrigin,
};
use mergus_cycle::{named_model, readers};
use mergus_project::{Effective, Origin, ReadModel, ReadProject, Setting, closest_name};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::catalog;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Whole};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use mergus_contracts::Diagnostic;

/// Whether `argument` is an error code: `MG-` and exactly four ASCII digits.
fn is_code(argument: &str) -> bool {
    argument
        .strip_prefix("MG-")
        .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Gives what `invocation` asks to explain (MG-REQ-0265), and returns the warnings of the
/// project when it must be read.
///
/// # Errors
///
/// Halts with the closest code or model for one that does not exist (MG-REQ-1352.3), and
/// when the project cannot be found or read.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let argument = invocation.value("argument").unwrap_or_default();
    if is_code(argument) {
        let text = catalog::file(argument).ok_or_else(|| CommandError::UnknownCode {
            given: argument.to_owned(),
            closest: closest_name(argument, catalog::codes()),
        })?;
        output.outcome(Outcome::Result(Box::new(CommandResult {
            catalog: Some(CatalogEntry {
                code: argument.to_owned(),
                text: text.to_owned(),
            }),
            ..no_result()
        })))?;
        return Ok(Vec::new());
    }
    let Whole { view, warnings } = models::read(ports, output.run_id())?;
    let read = &view.read;
    let model = named_model(read, argument)?;
    output.outcome(Outcome::Result(Box::new(CommandResult {
        model: Some(explained(read, model)),
        ..no_result()
    })))?;
    Ok(warnings)
}

/// The name, identifier, file, inputs and readers of `model`, then each effective option with
/// its value and origin (MG-REQ-1352.2, MG-REQ-0265.2).
fn explained(read: &ReadProject, model: &ReadModel) -> ExplainedModel {
    let options = model.options.options.iter().map(|(name, effective)| {
        let (list, settings) = match effective {
            Effective::Single(setting) => (false, std::slice::from_ref(setting)),
            Effective::List(items) => (true, items.as_slice()),
        };
        EffectiveOption {
            name: name.clone(),
            list,
            values: settings.iter().map(option_value).collect(),
        }
    });
    ExplainedModel {
        name: model.options.name.clone(),
        identifier: model.identifier.as_str().to_owned(),
        file: model.options.path.clone(),
        inputs: model.inputs.clone(),
        read_by: readers(read, &model.options.name)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        options: options.collect(),
    }
}

/// A value, its origin and, for a file, its place there.
fn option_value(setting: &Setting) -> OptionValue {
    let (origin, location) = match &setting.origin {
        Origin::File { path, line } => {
            let location = Location {
                file: path.clone(),
                line: i64::try_from(*line).unwrap_or(i64::MAX),
                column: None,
            };
            (OptionValueOrigin::File, Some(location))
        }
        Origin::Convention => (OptionValueOrigin::Convention, None),
        Origin::Default => (OptionValueOrigin::Default, None),
    };
    OptionValue {
        value: setting.value.to_string(),
        origin,
        location,
    }
}
