//! What `ls` found, as text for a person (MG-REQ-1305).

use mergus_contracts::generated::mergus_events_v1::SelectedModel;
use mergus_contracts::{Text, Value, text};

use super::recorded;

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
