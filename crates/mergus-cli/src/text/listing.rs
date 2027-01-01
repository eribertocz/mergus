//! What `ls` found, as text for a person (MG-REQ-1305).

use mergus_contracts::generated::mergus_events_v1::{SelectedModel, TriedExample};
use mergus_contracts::{Text, Value, text};

use super::recorded;

/// One line for each of `examples`, then how many are met.
pub(super) fn examples(examples: &[TriedExample]) -> Vec<Text> {
    let line = |it: &TriedExample| {
        let (model, name) = (&it.model, &it.name);
        match it.met {
            true => text!("cli-example-met", model, name),
            false => text!("cli-example-not-met", model, name),
        }
    };
    let mut lines: Vec<Text> = examples.iter().map(line).collect();
    let met = examples.iter().filter(|it| it.met).count();
    lines.push(text!("cli-examples", met, all = examples.len()));
    lines
}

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
