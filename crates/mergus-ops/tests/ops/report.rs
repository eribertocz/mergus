//! The run report (MG-REQ-1106).

#[cfg(test)]
use crate::common;

use common::{FILES, RUN, event, finished, settings, temp_root};
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_run_report_v1::{
    Boundary, BoundaryTransport, Gate, GateStatus, Model, ModelAction, Period,
};
use mergus_ops::{
    CANCELLED, JournalLines, LineKind, NO_GOLD, Planned, REPORTS_DIR, clean, run_report,
    write_report,
};
use mergus_ports::FileSystem;
use serde_json::{Value, json};

const T0: &str = "2026-11-22T10:00:00Z";
const T1: &str = "2026-11-22T10:00:05Z";

/// The `run_started` event of `RUN`, started by `alice`.
fn started() -> Value {
    event(
        RUN,
        "run_started",
        1,
        T0,
        json!({"command": "run", "arguments": ["run"], "environment": "prod",
               "actor": {"id": "alice", "kind": "person"}}),
    )
}

/// The journal of `RUN` with `lines` between `run_started` and `run_finished` of `exit_code`.
fn journal(lines: Vec<(LineKind, Value)>, exit_code: i64) -> JournalLines {
    let mut all = vec![(LineKind::Event, started())];
    all.extend(lines);
    all.push((LineKind::Event, finished(RUN, T1, exit_code)));
    JournalLines {
        path: "journal".to_owned(),
        run_id: RUN.to_owned(),
        lines: all,
    }
}

/// The step of `model` the plan decided as `action`.
fn planned(model: &str, action: ModelAction, periods: Vec<Period>) -> Model {
    Model {
        model: model.to_owned(),
        action,
        periods,
        rows: None,
        duration_ms: None,
        boundaries: Vec::new(),
    }
}

fn failing_row(number: i64) -> (LineKind, Value) {
    (
        LineKind::FailingRow,
        json!({"run_id": RUN, "model": "orders", "test": "not_null_id", "row_number": number,
               "row": "{\"id\":null}", "recorded_at": T1}),
    )
}

/// A plan of three steps, `full`, `incremental` with a period and a boundary, and `skip`.
fn three_steps() -> Planned {
    let period = Period {
        start: "2026-11-21T00:00:00Z".to_owned(),
        end: "2026-11-22T00:00:00Z".to_owned(),
    };
    let mut daily = planned("daily", ModelAction::Incremental, vec![period]);
    daily.boundaries.push(Boundary {
        from: 0,
        to: 1,
        columns: vec!["id".to_owned()],
        transport: BoundaryTransport::Arrow,
    });
    Planned {
        plan_id: Some("a".repeat(64)),
        models: vec![
            planned("orders", ModelAction::Full, Vec::new()),
            daily,
            planned("dim", ModelAction::Skip, Vec::new()),
        ],
        gates: vec![Gate {
            gate: "type_passport".to_owned(),
            status: GateStatus::Passed,
        }],
        not_published: None,
    }
}

/// The journal of a run that ran `orders`, tested it and published.
fn published_run() -> JournalLines {
    journal(
        vec![
            (
                LineKind::Event,
                event(
                    RUN,
                    "step_finished",
                    3,
                    T1,
                    json!({"step_id": "s1", "model": "orders", "status": "succeeded",
                           "rows": 42, "bytes": 10, "duration_ms": 17}),
                ),
            ),
            (
                LineKind::Event,
                event(
                    RUN,
                    "quality_result",
                    4,
                    T1,
                    json!({"model": "orders", "test": "not_null_id", "status": "warned",
                           "failing_rows": 2}),
                ),
            ),
            failing_row(1),
            failing_row(2),
            (
                LineKind::Event,
                event(
                    RUN,
                    "published",
                    5,
                    T1,
                    json!({"environment": "prod", "manifest_id": "b".repeat(64)}),
                ),
            ),
        ],
        0,
    )
}

/// The report of [`three_steps`] and [`published_run`].
fn expected() -> Value {
    json!({
        "contract": "mergus_run_report", "contract_version": 1, "run_id": RUN,
        "command": "run", "environment": "prod",
        "actor": {"id": "alice", "kind": "person"},
        "started_at": T0, "finished_at": T1, "status": "succeeded", "exit_code": 0,
        "plan_id": "a".repeat(64),
        "models": [
            {"model": "orders", "action": "full", "periods": [], "rows": 42,
             "duration_ms": 17, "boundaries": []},
            {"model": "daily", "action": "incremental",
             "periods": [{"start": "2026-11-21T00:00:00Z", "end": "2026-11-22T00:00:00Z"}],
             "boundaries": [{"from": 0, "to": 1, "columns": ["id"], "transport": "arrow"}]},
            {"model": "dim", "action": "skip", "periods": [], "boundaries": []},
        ],
        "gates": [{"gate": "type_passport", "status": "passed"}],
        "tests": [{"model": "orders", "test": "not_null_id", "status": "warned",
                   "failing_rows": 2}],
        "failing_row_samples": [{"model": "orders", "test": "not_null_id", "rows": 2}],
        "manifest_id": "b".repeat(64),
    })
}

#[test]
fn mg_req_1106_run_report_contents() {
    let root = temp_root("report");
    let settings = settings(&root);
    let report = run_report(&published_run(), &three_steps()).unwrap();
    write_report(&FILES, &settings, &report).unwrap();
    let path = settings.report(RUN);
    assert_eq!(
        path,
        settings.dir.join(REPORTS_DIR).join(format!("{RUN}.json"))
    );
    let bytes = FILES.read(&path).unwrap();
    let written: Value = serde_json::from_slice(&bytes).unwrap();
    // MG-REQ-1106.1: the canonical JSON of the document.
    assert_eq!(String::from_utf8(bytes).unwrap(), canonical_json(&written));
    assert_eq!(written, expected());
    // MG-REQ-1106.5: the report follows the detail retention, like the log file.
    clean(
        &FILES,
        &settings,
        &root.join("none.jsonl"),
        &[RUN.to_owned()],
    );
    assert!(!FILES.exists(&path).unwrap());
}

#[test]
fn mg_req_1106_report_of_a_run_failed_before_planning() {
    let diagnostic = event(
        RUN,
        "diagnostic",
        2,
        T1,
        json!({"code": "MG-0301", "severity": "error", "message": "m", "hint": "h"}),
    );
    let warning = event(
        RUN,
        "diagnostic",
        3,
        T1,
        json!({"code": "MG-1101", "severity": "warning", "message": "m", "hint": "h"}),
    );
    let lines = journal(
        vec![(LineKind::Event, warning), (LineKind::Event, diagnostic)],
        3,
    );
    let report = run_report(&lines, &Planned::default()).unwrap();
    let value = report.value();
    assert_eq!(value["status"], "failed");
    assert_eq!(value["exit_code"], 3);
    assert_eq!(value["error_code"], "MG-0301");
    assert_eq!(value["not_published"], "MG-0301");
    assert!(value.get("plan_id").is_none());
    assert!(value.get("manifest_id").is_none());
    assert_eq!(value["models"], json!([]));
}

#[test]
fn mg_req_1106_nothing_to_publish_when_every_step_was_skipped() {
    let plan = Planned {
        plan_id: Some("c".repeat(64)),
        models: vec![planned("orders", ModelAction::Skip, Vec::new())],
        gates: Vec::new(),
        not_published: None,
    };
    let report = run_report(&journal(Vec::new(), 0), &plan).unwrap();
    assert_eq!(report.value()["not_published"], "nothing_to_publish");
    assert!(report.value().get("error_code").is_none());
}

#[test]
fn mg_req_1106_cause_of_a_run_that_published_nothing_without_error() {
    let computed = || Planned {
        plan_id: Some("c".repeat(64)),
        models: vec![planned("orders", ModelAction::Full, Vec::new())],
        gates: Vec::new(),
        not_published: None,
    };
    for cause in [CANCELLED, NO_GOLD, "MG-1205"] {
        let plan = Planned {
            not_published: Some(cause.to_owned()),
            ..computed()
        };
        let report = run_report(&journal(Vec::new(), 0), &plan).unwrap();
        assert_eq!(report.value()["not_published"], cause);
    }
    // A computed run with no manifest and no cause is a defect, not a report.
    assert!(run_report(&journal(Vec::new(), 0), &computed()).is_err());
}

#[test]
fn mg_req_1106_report_needs_an_actor() {
    let mut lines = journal(Vec::new(), 0);
    if let Some((_, data)) = lines.lines.first_mut()
        && let Some(object) = data.as_object_mut()
    {
        object.remove("actor");
    }
    assert!(run_report(&lines, &Planned::default()).is_err());
}
