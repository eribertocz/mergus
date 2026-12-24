//! What `ls` found, as text for a person (MG-REQ-1305, MG-REQ-0698).

use std::fmt::Write as _;

use mergus_contracts::generated::mergus_events_v1::{DeclaredParameter, SelectedModel};

/// One line per selected model, `<model>: <reasons>`.
pub(super) fn models(selected: &[SelectedModel]) -> String {
    let lines = selected.iter();
    lines
        .map(|model| format!("{}: {}\n", model.name, model.reasons.join("; ")))
        .collect()
}

/// One line per parameter a step may use.
pub(super) fn parameters(parameters: &[DeclaredParameter]) -> String {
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
