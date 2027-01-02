//! The messages that the documents of the commands hold in English, read back for a person.

use mergus_contracts::{Recorded, Text};

/// The messages that the documents of the commands hold in English (MG-REQ-1320.1), read here
/// in the language of the person.
const RECORDED: [Recorded; 27] = [
    ("cycle-select-every", &[]),
    ("cycle-select-upstream", &["name"]),
    ("cycle-select-downstream", &["name"]),
    ("cycle-select-named", &[]),
    ("cycle-select-tag", &["tag"]),
    ("cycle-select-source", &["source"]),
    ("cycle-select-path", &["path"]),
    ("cycle-select-changed", &[]),
    ("ops-inputs-last-checked", &["checked_at", "fresh"]),
    ("ops-tests-warned", &["warned"]),
    ("ops-last-run-failed-with", &["run_id", "code"]),
    ("ops-last-run-failed", &["run_id"]),
    ("ops-no-python-columns", &[]),
    (
        "plan-numbered",
        &["model", "step", "name", "stored", "first"],
    ),
    ("project-lineage-none", &["path", "line", "name"]),
    ("project-lineage-python", &["path", "line", "name"]),
    ("project-lineage-made", &["path", "line", "name"]),
    ("project-run-date", &[]),
    ("project-run-time", &[]),
    ("project-period-start", &[]),
    ("project-period-end", &[]),
    ("schedule-due", &["model", "fresh"]),
    ("schedule-fired", &["trigger"]),
    ("schedule-found", &["trigger", "source"]),
    ("schedule-braked", &["count"]),
    ("schedule-paused", &[]),
    IMPACT,
];

/// What reading a source costs it (MG-REQ-0432).
const IMPACT: Recorded = (
    "source-impact",
    &[
        "source_name",
        "table",
        "rows",
        "index",
        "window",
        "load",
        "connections",
        "chunk_rows",
        "pause",
    ],
);

/// The text `english` of a document, as the person reads it.
pub(super) fn recorded(english: &str) -> Text {
    Text::recorded(english, &RECORDED)
}

#[cfg(test)]
mod tests {
    use mergus_contracts::{Language, Text};

    use super::{RECORDED, recorded};

    /// Each message a document holds in English is read back with its variables.
    #[test]
    fn mg_req_1320_1_a_recorded_message_is_read_in_the_language_of_the_person() {
        for (key, names) in RECORDED {
            let values = names.iter().zip(100..);
            let told = values.fold(Text::new(key), |text, (name, value)| {
                text.with(name, format!("v{value}"))
            });
            let read = recorded(&told.to_string());
            let spanish = told.render(Language::Spanish);
            assert_eq!(read.render(Language::Spanish), spanish, "{key}");
            assert_ne!(spanish, told.to_string(), "{key}");
            assert_eq!(read, told, "{key}");
        }
    }
}
