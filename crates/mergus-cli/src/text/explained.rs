//! What `explain` says of a model (MG-REQ-1352.2).

use std::fmt::Write as _;

use mergus_contracts::generated::mergus_events_v1::{
    EffectiveOption, ExplainedModel, OptionValue, OptionValueOrigin,
};

/// The name, identifier, file, inputs and readers of `model`, then each effective option with
/// its value and origin.
pub(super) fn lines(model: &ExplainedModel) -> String {
    let list = |items: &[String]| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let mut text = format!(
        "model: {}\nidentifier: {}\nfile: {}\ninputs: {}\nread by: {}\noptions:\n",
        model.name,
        model.identifier,
        model.file,
        list(&model.inputs),
        list(&model.read_by),
    );
    for option in &model.options {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "  {} = {}", option.name, values(option));
    }
    text
}

/// The values of `option`, each with its origin.
fn values(option: &EffectiveOption) -> String {
    let values: Vec<String> = option.values.iter().map(value).collect();
    match (option.list, values.is_empty()) {
        (true, true) => "[] (default)".to_owned(),
        (true, false) => format!("[{}]", values.join(", ")),
        (false, _) => values.concat(),
    }
}

/// A value and its origin: `<value> (<origin>)`.
fn value(found: &OptionValue) -> String {
    let origin = match (&found.location, found.origin) {
        (Some(place), _) => format!("{}:{}", place.file, place.line),
        (None, OptionValueOrigin::Convention) => "convention".to_owned(),
        (None, _) => "default".to_owned(),
    };
    format!("{} ({origin})", found.value)
}
