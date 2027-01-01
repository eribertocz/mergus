//! The human output of `schedule status`: one line per fact (MG-REQ-0750.1).

use mergus_contracts::{Text, Value as Variable, text};
use serde_json::Value;

use super::recorded;

/// The text of `value`, `-` when it has none.
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("-")
}

/// The lines of the `mergus_schedule` document `document`; a trigger with no next time
/// within a year shows `never`.
pub(super) fn lines(document: &Value) -> Vec<Text> {
    let mut lines = state(document);
    for trigger in document["triggers"].as_array().into_iter().flatten() {
        let next = trigger["next_at"].as_str();
        lines.push(text!(
            "cli-schedule-trigger",
            name = text(&trigger["name"]),
            kind = text(&trigger["kind"]),
            next = next.map_or_else(|| text!("cli-never"), Text::verbatim),
            last = text(&trigger["last_fired_at"])
        ));
    }
    for table in document["tables"].as_array().into_iter().flatten() {
        let age = table["age_seconds"]
            .as_i64()
            .map_or_else(|| "-".to_owned(), |age| format!("{age}s"));
        lines.push(text!(
            "cli-schedule-table",
            model = text(&table["model"]),
            fresh = text(&table["fresh"]),
            age,
            due_at = text(&table["due_at"])
        ));
    }
    lines
}

/// The lines of the scheduler, the pause, the failures, the lease, the runs and what waits.
fn state(document: &Value) -> Vec<Text> {
    let mut lines = vec![
        if document["scheduler_running"] == true {
            text!("cli-scheduler-running")
        } else {
            text!("cli-scheduler-not-running")
        },
        match document["paused"].as_bool() {
            Some(true) => {
                let reason = recorded(text(&document["paused_reason"]));
                text!("cli-schedule-is-paused", reason)
            }
            _ => text!("cli-schedule-not-paused"),
        },
        text!(
            "cli-schedule-failed-runs",
            count = document["failed_runs"].to_string()
        ),
    ];
    if let Some(lease) = document.get("lease") {
        lines.push(text!(
            "cli-schedule-lease",
            command = text(&lease["command"]),
            run_id = text(&lease["run_id"]),
            host = text(&lease["host"]),
            until = text(&lease["expires_at"])
        ));
    }
    if let Some(run) = document.get("run_in_progress") {
        lines.push(text!("cli-schedule-run", run_id = text(&run["run_id"])));
    }
    lines.extend(waiting(document));
    lines
}

/// The lines of the run, the loads and the retry that wait.
fn waiting(document: &Value) -> Vec<Text> {
    let mut lines = Vec::new();
    if let Some(pending) = document.get("pending") {
        let reasons = pending["reasons"].as_array().into_iter().flatten();
        let reasons = reasons.map(|reason| recorded(text(reason))).collect();
        lines.push(text!(
            "cli-schedule-pending",
            since = text(&pending["since"]),
            reasons = Variable::Listed(reasons, "; ")
        ));
    }
    if let Some(names) = document["pending_loads"].as_array() {
        let names: Vec<&str> = names.iter().map(text).collect();
        lines.push(text!(
            "cli-schedule-pending-loads",
            names = names.join(", ")
        ));
    }
    if let Some(retry) = document.get("retry") {
        lines.push(text!(
            "cli-schedule-retry",
            at = text(&retry["at"]),
            left = retry["retries_left"].to_string()
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::waiting;

    /// What waits is told, each thing in a line, and nothing when nothing waits.
    #[test]
    fn mg_req_0750_1_what_waits_is_told() {
        let document = json!({
            "pending": {"since": "2026-11-23T01:00:00.000Z", "reasons": ["a person asked"]},
            "pending_loads": ["raw.orders", "raw.visits"],
            "retry": {"at": "2026-11-23T02:00:00.000Z", "retries_left": 2},
        });
        let lines: Vec<String> = waiting(&document).iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                "pending since 2026-11-23T01:00:00.000Z: a person asked",
                "loads pending: raw.orders, raw.visits",
                "retry at 2026-11-23T02:00:00.000Z, 2 left",
            ]
        );
        assert!(waiting(&json!({})).is_empty());
    }
}
