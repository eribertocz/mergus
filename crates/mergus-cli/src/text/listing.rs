//! What `ls` found, as text for a person (MG-REQ-1305, MG-REQ-0698).

use mergus_contracts::generated::mergus_events_v1::{DeclaredParameter, SelectedModel};
use mergus_contracts::{Text, Value, text};

use super::{list, recorded};

/// One line per selected model, `<model>: <reasons>`.
pub(super) fn models(selected: &[SelectedModel]) -> Vec<Text> {
    let lines = selected.iter();
    lines
        .map(|model| {
            let reasons = model.reasons.iter().map(|reason| recorded(reason));
            let reasons = Value::Listed(reasons.collect(), "; ");
            text!("cli-selected", model = &model.name, reasons)
        })
        .collect()
}

/// One line per parameter a step may use.
pub(super) fn parameters(parameters: &[DeclaredParameter]) -> Vec<Text> {
    let lines = parameters.iter();
    lines
        .map(|parameter| {
            let what = match (&parameter.value, &parameter.description) {
                (Some(value), _) => text!("cli-parameter-value", value),
                (None, Some(what)) => text!("cli-parameter-about", what = recorded(what)),
                (None, None) => Text::verbatim(""),
            };
            let read_by = if parameter.read_by.is_empty() {
                text!("cli-parameter-unread")
            } else {
                text!("cli-parameter-read", models = list(&parameter.read_by))
            };
            text!(
                "cli-parameter",
                name = &parameter.name,
                data_type = &parameter.r#type,
                what,
                origin = &parameter.origin,
                read_by
            )
        })
        .collect()
}
