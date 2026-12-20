//! The human output of `schedule status`: one line per fact (MG-REQ-0750.1).

use serde_json::Value;

/// The text of `value`, `-` when it has none.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or("-").to_owned()
}

/// The lines of the `mergus_schedule` document `document`; a trigger with no next time
/// within a year shows `never`.
pub(super) fn lines(document: &Value) -> String {
    let mut lines = state(document);
    for trigger in document["triggers"].as_array().into_iter().flatten() {
        lines.push(format!(
            "trigger {} ({}): next {}, last fired {}",
            text(&trigger["name"]),
            text(&trigger["kind"]),
            trigger["next_at"].as_str().unwrap_or("never"),
            text(&trigger["last_fired_at"])
        ));
    }
    for table in document["tables"].as_array().into_iter().flatten() {
        let age = table["age_seconds"]
            .as_i64()
            .map_or_else(|| "-".to_owned(), |age| format!("{age}s"));
        lines.push(format!(
            "table {} (fresh {}): age {age}, due at {}",
            text(&table["model"]),
            text(&table["fresh"]),
            text(&table["due_at"])
        ));
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The lines of the scheduler, the pause, the failures, the lease and the runs.
fn state(document: &Value) -> Vec<String> {
    let running = if document["scheduler_running"] == true {
        "running"
    } else {
        "not running"
    };
    let mut lines = vec![
        format!("scheduler: {running}"),
        match document["paused"].as_bool() {
            Some(true) => format!("paused: {}", text(&document["paused_reason"])),
            _ => "paused: no".to_owned(),
        },
        format!("failed runs: {}", document["failed_runs"]),
    ];
    if let Some(lease) = document.get("lease") {
        lines.push(format!(
            "lease: `{}` run {} on `{}` until {}",
            text(&lease["command"]),
            text(&lease["run_id"]),
            text(&lease["host"]),
            text(&lease["expires_at"])
        ));
    }
    if let Some(run) = document.get("run_in_progress") {
        lines.push(format!("run in progress: {}", text(&run["run_id"])));
    }
    if let Some(pending) = document.get("pending") {
        let reasons: Vec<String> = pending["reasons"]
            .as_array()
            .map(|reasons| reasons.iter().map(text).collect())
            .unwrap_or_default();
        lines.push(format!(
            "pending since {}: {}",
            text(&pending["since"]),
            reasons.join("; ")
        ));
    }
    if let Some(retry) = document.get("retry") {
        lines.push(format!(
            "retry at {}, {} left",
            text(&retry["at"]),
            retry["retries_left"]
        ));
    }
    lines
}
