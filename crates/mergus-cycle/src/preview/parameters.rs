//! The parameters a step was computed with (MG-REQ-0697.3).

use std::collections::BTreeSet;

use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_events_v1::UsedParameter;
use mergus_ops::{day, rfc3339};
use mergus_ports::Timestamp;
use mergus_project::{Parameters, RunParameters};

/// The origin of the run parameters, which Mergus sets.
pub const MERGUS: &str = "mergus";

/// The parameters `names`, each with its value and where it comes from: a run parameter's from
/// `run`, a project's from `declared` (MG-REQ-0697.3).
pub(super) fn used_parameters(
    names: &BTreeSet<String>,
    run: &RunParameters,
    declared: &Parameters,
) -> Vec<UsedParameter> {
    let used = |name: &String| {
        let (value, origin) = match parameter_value(run, name) {
            Some(value) => (value, MERGUS.to_owned()),
            None => {
                let found = declared.get(name)?;
                (canonical_json(&found.json), found.origin.to_string())
            }
        };
        let name = name.clone();
        Some(UsedParameter {
            name,
            value,
            origin,
        })
    };
    names.iter().filter_map(used).collect()
}

/// The value of the run parameter `name` in `values`, as canonical JSON, when it is one.
pub(super) fn parameter_value(values: &RunParameters, name: &str) -> Option<String> {
    let instant = |micros: i64| rfc3339(Timestamp::from_unix_nanos(i128::from(micros) * 1_000));
    let text = match name {
        "run_date" => day(Timestamp::from_unix_nanos(
            i128::from(values.run_date) * 86_400_000_000_000,
        )),
        // A `TIMESTAMP`, which has no offset.
        "run_time" => instant(values.run_time).trim_end_matches('Z').to_owned(),
        "period_start" => instant(values.period_start),
        "period_end" => instant(values.period_end),
        _ => return None,
    };
    Some(canonical_json(&serde_json::Value::String(text)))
}

#[cfg(test)]
mod tests {
    use mergus_project::RunParameters;

    use super::parameter_value;

    #[test]
    fn mg_req_0680_4_parameters_are_canonical_json() {
        let values = RunParameters {
            run_date: 20_809,
            ..RunParameters::default()
        };
        let value = |name| parameter_value(&values, name);
        assert_eq!(value("run_date").as_deref(), Some("\"2026-12-22\""));
        assert_eq!(
            value("run_time").as_deref(),
            Some("\"1970-01-01T00:00:00.000\"")
        );
        assert_eq!(value("min"), None);
        assert_eq!(
            value("period_start").as_deref(),
            Some("\"1970-01-01T00:00:00.000Z\"")
        );
    }
}
