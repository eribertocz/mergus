//! What `explain` says of a model (MG-REQ-1352.2).

use mergus_contracts::generated::mergus_events_v1::{
    EffectiveOption, ExplainedModel, OptionValue, OptionValueOrigin,
};
use mergus_contracts::{Text, Value, text};

use super::{list, row};

/// The name, identifier, file, inputs and readers of `model`, then each effective option with
/// its value and origin.
pub(super) fn lines(model: &ExplainedModel) -> Vec<Text> {
    let head = [
        text!("cli-model", model = &model.name),
        text!("cli-model-identifier", identifier = &model.identifier),
        text!("cli-model-file", file = &model.file),
        text!("cli-model-inputs", inputs = list(&model.inputs)),
        text!("cli-model-read-by", models = list(&model.read_by)),
        text!("cli-model-options"),
    ];
    let options = model.options.iter().map(|option| {
        text!(
            "cli-model-option",
            indent = "  ",
            name = &option.name,
            value = values(option)
        )
    });
    head.into_iter().chain(options).collect()
}

/// The values of `option`, each with its origin.
fn values(option: &EffectiveOption) -> Text {
    let values: Vec<Text> = option.values.iter().map(value).collect();
    match (option.list, values.is_empty()) {
        (true, true) => value_from("[]", text!("cli-origin-default")),
        (true, false) => text!("cli-option-list", values = Value::Listed(values, ", ")),
        (false, _) => row(values, ""),
    }
}

/// A value and its origin: `<value> (<origin>)`.
fn value(found: &OptionValue) -> Text {
    let origin = match (&found.location, found.origin) {
        (Some(place), _) => Text::verbatim(format!("{}:{}", place.file, place.line)),
        (None, OptionValueOrigin::Convention) => text!("cli-origin-convention"),
        (None, _) => text!("cli-origin-default"),
    };
    value_from(&found.value, origin)
}

/// `value`, which comes from `origin`.
fn value_from(value: &str, origin: Text) -> Text {
    text!("cli-value-from", value, origin)
}
