//! What `mergus ls --parameters` prints: every parameter a step may use, as text for a person and
//! as data (MG-REQ-0698, MG-REQ-0265.5).

use std::fmt::Write as _;

use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_events_v1::{CommandResult, DeclaredParameter};
use mergus_cycle::MERGUS;
use mergus_project::{RUN_PARAMETERS, ReadProject};

use crate::output::no_result;

/// Every parameter a step of `read` may use: those of a run, then those it declares, by name.
pub(crate) fn declared_parameters(read: &ReadProject) -> Vec<DeclaredParameter> {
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
        description: Some(run.description.to_owned()),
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

/// `parameters` as the result of the command.
pub(crate) fn result(parameters: Vec<DeclaredParameter>) -> CommandResult {
    CommandResult {
        parameters: Some(parameters),
        ..no_result()
    }
}

/// `parameters` for a person, one per line.
pub(crate) fn text(parameters: &[DeclaredParameter]) -> String {
    let mut text = String::new();
    for parameter in parameters {
        let (name, data_type, origin) = (&parameter.name, &parameter.r#type, &parameter.origin);
        let what = match (&parameter.value, &parameter.description) {
            (Some(value), _) => format!(" = {value}"),
            (None, Some(description)) => format!(": {description}"),
            (None, None) => String::new(),
        };
        let read_by = match parameter.read_by.as_slice() {
            [] => "read by no model".to_owned(),
            models => format!("read by {}", models.join(", ")),
        };
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{name} {data_type}{what} ({origin}); {read_by}");
    }
    text
}
