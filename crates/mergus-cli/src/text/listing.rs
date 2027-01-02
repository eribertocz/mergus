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

#[cfg(test)]
mod tests {
    use mergus_contracts::Language;
    use mergus_contracts::generated::mergus_events_v1::{Location, TriedExample};

    #[test]
    fn mg_req_0660_1_each_example_says_whether_it_is_met() {
        let example = |name: &str, met| TriedExample {
            model: "gold.total".to_owned(),
            name: name.to_owned(),
            met,
            location: Location {
                file: "total.model.yaml".to_owned(),
                line: 3,
                column: None,
            },
            missing: Vec::new(),
            extra: Vec::new(),
        };
        let examples = [
            example("one", true),
            example("two", false),
            example("three", false),
        ];
        let told = crate::text::shown(&super::examples(&examples), Language::English);
        let lines: Vec<&str> = told.lines().collect();
        assert_eq!(lines.len(), 4, "{told}");
        assert!(
            lines[0].contains("one") && lines[1].contains("two"),
            "{told}"
        );
        assert_ne!(lines[0].replace("one", "two"), lines[1]);
        assert!(lines[3].contains('1') && lines[3].contains('3'), "{told}");
    }
}
