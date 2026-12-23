//! `mergus explain <argument>` (MG-REQ-1310, MG-REQ-1352): an error code when the argument is
//! `MG-` and four digits, a model otherwise.

use std::fmt::Write as _;

use mergus_contracts::generated::mergus_events_v1::{
    CatalogEntry, CommandResult, EffectiveOption, ExplainedModel, Location, OptionValue,
    OptionValueOrigin,
};
use mergus_cycle::{CycleError, find_model, readers};
use mergus_project::{Effective, Origin, ReadModel, ReadProject, Setting, closest_name};

use crate::catalog;
use crate::error::CliError;
use crate::halt::Halt;
use crate::models::{self, Whole};
use crate::output::{Output, no_result};
use crate::run::Ports;
use mergus_contracts::Diagnostic;

/// Whether `argument` is an error code: `MG-` and exactly four ASCII digits.
pub(crate) fn is_code(argument: &str) -> bool {
    argument
        .strip_prefix("MG-")
        .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Prints what `mergus explain <argument>` explains, for a person and as data
/// (MG-REQ-0265), or returns the diagnostics of the project when it must be read and is not
/// valid.
///
/// # Errors
///
/// Halts with the closest code or model for one that does not exist (MG-REQ-1352.3), and when the project cannot be found or read.
pub(crate) fn explain(
    ports: &Ports<'_>,
    argument: &str,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    if is_code(argument) {
        let text = catalog::file(argument).ok_or_else(|| CliError::UnknownCode {
            given: argument.to_owned(),
            closest: closest_name(argument, catalog::codes()),
        })?;
        output.set_result(CommandResult {
            catalog: Some(CatalogEntry {
                code: argument.to_owned(),
                text: text.to_owned(),
            }),
            ..no_result()
        });
        output.report(text)?;
        return Ok(Vec::new());
    }
    let Whole { view, warnings } = models::read(ports, output.run_id())?;
    let read = &view.read;
    let model = find_model(read, argument).ok_or_else(|| {
        let names = read.models.iter().map(|model| model.options.name.as_str());
        CycleError::unknown("model", argument, names)
    })?;
    output.set_result(CommandResult {
        model: Some(explained(read, model)),
        ..no_result()
    });
    output.report(&describe(read, model))?;
    Ok(warnings)
}

/// The name, identifier, file, inputs and readers of `model`, then each effective option
/// with its value and origin (MG-REQ-1352.2).
fn describe(read: &ReadProject, model: &ReadModel) -> String {
    let list = |items: Vec<&str>| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let mut text = format!(
        "model: {}\nidentifier: {}\nfile: {}\ninputs: {}\nread by: {}\noptions:\n",
        model.options.name,
        model.identifier.as_str(),
        model.options.path,
        list(model.inputs.iter().map(String::as_str).collect()),
        list(readers(read, &model.options.name)),
    );
    for (name, effective) in &model.options.options {
        let value = match effective {
            Effective::Single(setting) => setting_text(setting),
            Effective::List(items) if items.is_empty() => "[] (default)".to_owned(),
            Effective::List(items) => {
                let items: Vec<String> = items.iter().map(setting_text).collect();
                format!("[{}]", items.join(", "))
            }
        };
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "  {name} = {value}");
    }
    text
}

/// A value and its origin: `<value> (<origin>)`.
fn setting_text(setting: &Setting) -> String {
    let origin = match &setting.origin {
        Origin::File { path, line } => format!("{path}:{line}"),
        Origin::Convention => "convention".to_owned(),
        Origin::Default => "default".to_owned(),
    };
    format!("{} ({origin})", setting.value)
}

/// What [`describe`] says of `model`, as data (MG-REQ-0265.2).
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
