//! `mergus explain <argument>` (MG-REQ-1310, MG-REQ-1352): an error code when the argument is
//! `MG-` and four digits, a model otherwise.

use std::fmt::Write as _;

use mergus_contracts::generated::mergus_events_v1::{
    CatalogEntry, CommandResult, EffectiveOption, ExplainedModel, Location, OptionValue,
    OptionValueOrigin,
};
use mergus_project::{Effective, Origin, Setting, closest_name};

use crate::catalog;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::models::{self, Project, ProjectModel, Whole};
use crate::output::{Output, no_result};
use crate::run::Ports;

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
/// Fails with [`CliError::UnknownCode`] or [`CliError::UnknownName`], naming the closest
/// code or model (MG-REQ-1352.3), and when the project cannot be found or read.
pub(crate) fn explain(
    ports: &Ports<'_>,
    argument: &str,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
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
        return output.report(text).map(|()| Vec::new());
    }
    let Whole {
        project, warnings, ..
    } = match models::read(ports, output.run_id())? {
        Ok(whole) => whole,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let model = project
        .model(argument)
        .ok_or_else(|| CliError::UnknownName {
            kind: "model",
            given: argument.to_owned(),
            closest: closest_name(argument, project.models.iter().map(ProjectModel::name))
                .map(str::to_owned),
        })?;
    output.set_result(CommandResult {
        model: Some(explained(&project, model)),
        ..no_result()
    });
    output.report(&describe(&project, model))?;
    Ok(warnings)
}

/// The name, identifier, file, inputs and readers of `model`, then each effective option
/// with its value and origin (MG-REQ-1352.2).
fn describe(project: &Project, model: &ProjectModel) -> String {
    let list = |items: Vec<&str>| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let mut text = format!(
        "model: {}\nidentifier: {}\nfile: {}\ninputs: {}\nread by: {}\noptions:\n",
        model.name(),
        model.identifier.as_str(),
        model.path(),
        list(model.inputs.iter().map(String::as_str).collect()),
        list(project.readers(model.name())),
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
fn explained(project: &Project, model: &ProjectModel) -> ExplainedModel {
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
        name: model.name().to_owned(),
        identifier: model.identifier.as_str().to_owned(),
        file: model.path().to_owned(),
        inputs: model.inputs.clone(),
        read_by: project
            .readers(model.name())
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
