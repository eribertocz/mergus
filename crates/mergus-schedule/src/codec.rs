//! The JSON of the schedule state (MG-REQ-0749.4): its layout is internal, not a contract.

use std::collections::BTreeMap;

use mergus_catalog::{parse_rfc3339, rfc3339};
use mergus_load::ListedFile;
use mergus_ports::Timestamp;
use serde_json::{Map, Value, json};

use super::decision::{HeldBy, TableDecision};
use super::state::{InProgress, Pending, Retry, ScheduleState, TriggerState};

fn time(value: &Value) -> Option<Timestamp> {
    value.as_str().and_then(parse_rfc3339)
}

fn times(value: Option<Timestamp>) -> Value {
    value.map_or(Value::Null, |at| Value::from(rfc3339(at)))
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(text).collect())
        .unwrap_or_default()
}

fn number(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|value| u32::try_from(value).ok())
}

/// `value` read by `read`: `Some(None)` when it is absent or null, `None` when it is not one.
fn optional<T>(value: Option<&Value>, read: fn(&Value) -> Option<T>) -> Option<Option<T>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(value) => read(value).map(Some),
    }
}

fn in_progress(run: &Value) -> Option<InProgress> {
    Some(InProgress {
        pid: number(run.get("pid")?)?,
        started_at: time(run.get("started_at")?)?,
        run_id: run.get("run_id").and_then(text),
        reasons: run.get("reasons").map(texts).unwrap_or_default(),
        selection: run.get("selection").map(texts).unwrap_or_default(),
        retries_left: run.get("retries_left").and_then(number).unwrap_or_default(),
        loads: run
            .get("loads")
            .and_then(Value::as_bool)
            .unwrap_or_default(),
        loads_failed: run
            .get("loads_failed")
            .and_then(Value::as_bool)
            .unwrap_or_default(),
    })
}

fn listed(file: &Value) -> Option<ListedFile> {
    Some(ListedFile {
        path: text(file.get("path")?)?,
        size: file.get("size")?.as_u64()?,
        modified: text(file.get("modified")?)?,
    })
}

fn triggers(value: &Value) -> Option<BTreeMap<String, TriggerState>> {
    let mut triggers = BTreeMap::new();
    for (name, trigger) in value.as_object()? {
        let files = trigger
            .get("files")
            .and_then(Value::as_array)
            .map(|files| files.iter().filter_map(listed).collect())
            .unwrap_or_default();
        triggers.insert(
            name.clone(),
            TriggerState {
                last_fired_at: trigger.get("last_fired_at").and_then(time),
                last_checked_at: trigger.get("last_checked_at").and_then(time),
                files,
            },
        );
    }
    Some(triggers)
}

fn pending(pending: &Value) -> Option<Pending> {
    Some(Pending {
        since: time(pending.get("since")?)?,
        reasons: pending.get("reasons").map(texts).unwrap_or_default(),
        selections: optional(pending.get("selections"), |found| {
            Some(texts(found).into_iter().collect())
        })?,
    })
}

fn retry(retry: &Value) -> Option<Retry> {
    Some(Retry {
        at: time(retry.get("at")?)?,
        retries_left: number(retry.get("retries_left")?)?,
        reasons: retry.get("reasons").map(texts).unwrap_or_default(),
        selection: retry.get("selection").map(texts).unwrap_or_default(),
    })
}

/// The JSON of `triggers`.
fn triggers_json(triggers: &BTreeMap<String, TriggerState>) -> Map<String, Value> {
    triggers
        .iter()
        .map(|(name, trigger)| {
            let files: Vec<Value> = trigger
                .files
                .iter()
                .map(
                    |file| json!({"path": file.path, "size": file.size, "modified": file.modified}),
                )
                .collect();
            let entry = json!({
                "last_fired_at": times(trigger.last_fired_at),
                "last_checked_at": times(trigger.last_checked_at),
                "files": files,
            });
            (name.clone(), entry)
        })
        .collect()
}

/// The JSON of what waits.
fn pending_json(pending: &Pending) -> Value {
    json!({
        "since": rfc3339(pending.since),
        "reasons": pending.reasons,
        "selections": pending.selections,
    })
}

/// The JSON of `decision`.
fn decision_json(decision: &TableDecision) -> Value {
    match decision {
        TableDecision::Ran {
            at,
            reasons,
            run_id,
        } => json!({"decision": "ran", "at": rfc3339(*at), "reasons": reasons, "run_id": run_id}),
        TableDecision::Waiting {
            at,
            due_at,
            held_by,
        } => json!({
            "decision": "waiting",
            "at": rfc3339(*at),
            "due_at": times(*due_at),
            "held_by": held_by.map(HeldBy::name),
        }),
    }
}

/// The decision of `found`; `None` when it is not one.
fn decision(found: &Value) -> Option<TableDecision> {
    let at = time(found.get("at")?)?;
    match found.get("decision")?.as_str()? {
        "ran" => Some(TableDecision::Ran {
            at,
            reasons: found.get("reasons").map(texts).unwrap_or_default(),
            run_id: found.get("run_id").and_then(text),
        }),
        "waiting" => Some(TableDecision::Waiting {
            at,
            due_at: found.get("due_at").and_then(time),
            held_by: found
                .get("held_by")
                .and_then(Value::as_str)
                .and_then(HeldBy::named),
        }),
        _ => None,
    }
}

impl ScheduleState {
    /// The JSON of the state.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let triggers = triggers_json(&self.triggers);
        json!({
            "paused": self.paused,
            "loads_paused": self.loads_paused,
            "paused_reason": self.paused_reason,
            "failed_runs": self.failed_runs,
            "last_tick": times(self.last_tick),
            "run_in_progress": self.run_in_progress.as_ref().map(|run| json!({
                "pid": run.pid,
                "started_at": rfc3339(run.started_at),
                "run_id": run.run_id,
                "reasons": run.reasons,
                "selection": run.selection,
                "retries_left": run.retries_left,
                "loads": run.loads,
                "loads_failed": run.loads_failed,
            })),
            "triggers": triggers,
            "pending": self.pending.as_ref().map(pending_json),
            "pending_loads": self.pending_loads.as_ref().map(pending_json),
            "retry": self.retry.as_ref().map(|retry| json!({
                "at": rfc3339(retry.at),
                "retries_left": retry.retries_left,
                "reasons": retry.reasons,
                "selection": retry.selection,
            })),
            "last_run_id": self.last_run_id,
            "brake_unrecorded": self.brake_unrecorded,
            "decisions": self
                .decisions
                .iter()
                .map(|(model, decision)| (model.clone(), decision_json(decision)))
                .collect::<Map<String, Value>>(),
        })
    }

    /// The state of `bytes`; `None` when they are not one.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let object = value.as_object()?;
        let run_in_progress = optional(object.get("run_in_progress"), in_progress)?;
        let triggers = triggers(object.get("triggers")?)?;
        let waiting = |name: &str| optional(object.get(name), pending);
        let (pending, pending_loads) = (waiting("pending")?, waiting("pending_loads")?);
        let paused = object.get("paused")?.as_bool()?;
        // The state of a release before the two halves: its pause was of both.
        let loads_paused = object.get("loads_paused").and_then(Value::as_bool);
        let retry = optional(object.get("retry"), retry)?;
        Some(Self {
            paused,
            loads_paused: loads_paused.unwrap_or(paused),
            paused_reason: object.get("paused_reason").and_then(text),
            failed_runs: number(object.get("failed_runs")?)?,
            last_tick: object.get("last_tick").and_then(time),
            run_in_progress,
            triggers,
            pending,
            pending_loads,
            retry,
            last_run_id: object.get("last_run_id").and_then(text),
            brake_unrecorded: object
                .get("brake_unrecorded")
                .and_then(Value::as_bool)
                .unwrap_or_default(),
            decisions: object
                .get("decisions")
                .and_then(Value::as_object)
                .map(|decisions| {
                    decisions
                        .iter()
                        .filter_map(|(model, found)| Some((model.clone(), decision(found)?)))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}
