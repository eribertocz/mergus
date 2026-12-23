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
    let instant = |micros: i64| {
        let text = rfc3339(Timestamp::from_unix_nanos(i128::from(micros) * 1_000));
        // The text has milliseconds: the microseconds left are said too, never cut.
        match (micros.rem_euclid(1_000), text.strip_suffix('Z')) {
            (left @ 1.., Some(whole)) => format!("{whole}{left:03}Z"),
            _ => text,
        }
    };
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
            run_time: 1_797_903_000_000_000,
            period_start: 1_797_903_000_500_000,
            period_end: 1_797_906_600_000_000,
        };
        let value = |name| parameter_value(&values, name);
        assert_eq!(value("run_date").as_deref(), Some("\"2026-12-22\""));
        assert_eq!(
            value("run_time").as_deref(),
            Some("\"2026-12-22T01:30:00.000\"")
        );
        assert_eq!(
            value("period_start").as_deref(),
            Some("\"2026-12-22T01:30:00.500Z\"")
        );
        assert_eq!(
            value("period_end").as_deref(),
            Some("\"2026-12-22T02:30:00.000Z\"")
        );
        assert_eq!(value("min"), None);
        let values = RunParameters {
            period_end: 253_402_300_799_999_999,
            ..values
        };
        assert_eq!(
            parameter_value(&values, "period_end").as_deref(),
            Some("\"9999-12-31T23:59:59.999999Z\"")
        );
    }
}
