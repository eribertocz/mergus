//! MG-REQ-1106, MG-REQ-1108: the run report of a journaled command and who started it.

use std::path::{Path, PathBuf};

use mergus_contracts::canonical_json;
use mergus_ports::real::RealDatabase;
use mergus_ports::{FileSystem, sql};
use mergus_sim::{SimEnvironment, SimRandom};
use serde_json::{Value, json};

use super::FileOps;
use crate::tests::run::orders;
use crate::tests::{Outcome, ROOT, Setup};

/// Runs `mergus <args>` on the orders project in `files`, with variables that name another
/// user, which must not become the actor.
fn run(files: &dyn FileSystem, args: &[&str], ops: &FileOps) -> Outcome {
    let random = SimRandom::new(7);
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let setup = Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[
            ("PATH", "/usr/bin"),
            ("USER", "mallory"),
            ("LOGNAME", "mallory"),
            ("USERNAME", "mallory"),
            ("MERGUS_ACTOR", "mallory"),
        ],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    };
    setup.run_with_ops_and_database(ops, &database)
}

/// The path of the report of `run_id`.
fn report_path(run_id: &str) -> PathBuf {
    Path::new(ROOT)
        .join(".mergus")
        .join("ops")
        .join("reports")
        .join(format!("{run_id}.json"))
}

/// The report of `run_id` in `files`, checked to be its canonical JSON.
fn report(files: &dyn FileSystem, run_id: &str) -> Value {
    let text = String::from_utf8(files.read(&report_path(run_id)).unwrap()).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(text, canonical_json(&value));
    value
}

#[test]
fn mg_req_1108_run_records_who_started_it() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["run", "--json"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let actor = json!({"id": SimEnvironment::DEFAULT_ACCOUNT, "kind": "person"});
    let events = outcome.events();
    // MG-REQ-1107.1: every event of the run names the actor of the process, not a variable.
    assert!(
        events.iter().all(|event| event["actor"] == actor),
        "{events:?}"
    );
    let run_id = events[0]["run_id"].as_str().unwrap();
    assert_eq!(
        ops.strings(&sql!("SELECT actor_id || ' ' || actor_kind FROM runs")),
        [format!("{} person", SimEnvironment::DEFAULT_ACCOUNT)]
    );
    assert_eq!(report(&files, run_id)["actor"], actor);
}

/// Checks that the `models` of `report` are the planned steps of `outcome`, in plan order,
/// each with the rows and duration of its `step_finished` event.
fn check_models(outcome: &Outcome, report: &Value) {
    let plan_ready = outcome.of("plan_ready");
    let planned: Vec<&Value> = plan_ready[0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| &step["model"])
        .collect();
    let models = report["models"].as_array().unwrap();
    assert_eq!(
        models
            .iter()
            .map(|model| &model["model"])
            .collect::<Vec<_>>(),
        planned
    );
    let finished = outcome.of("step_finished");
    for model in models {
        let finished = finished
            .iter()
            .find(|event| event["model"] == model["model"])
            .unwrap();
        assert_eq!(model["action"], "full");
        assert_eq!(model["periods"], json!([]));
        assert_eq!(model["rows"], finished["rows"]);
        assert_eq!(model["duration_ms"], finished["duration_ms"]);
    }
}

#[test]
fn mg_req_1106_run_writes_its_report() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["run", "--json"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let events = outcome.events();
    let run_id = events[0]["run_id"].as_str().unwrap();
    let report = report(&files, run_id);
    assert_eq!(report["contract"], "mergus_run_report");
    assert_eq!(report["run_id"], run_id);
    assert_eq!(report["command"], "run");
    assert_eq!(report["status"], "succeeded");
    assert_eq!(report["exit_code"], 0);
    assert_eq!(report["started_at"], events[0]["timestamp"]);
    assert_eq!(report["finished_at"], events.last().unwrap()["timestamp"]);
    assert_eq!(report["plan_id"].as_str().map(str::len), Some(64));
    check_models(&outcome, &report);
    let gates = report["gates"].as_array().unwrap();
    assert!(!gates.is_empty());
    assert!(
        gates.iter().all(|gate| gate["status"] == "passed"),
        "{gates:?}"
    );
    // The orders project has no `[gold]`: stage 6 is skipped (MG-REQ-0719.5).
    assert_eq!(report["not_published"], "no_gold");
    assert!(report.get("manifest_id").is_none());
}

#[test]
fn mg_req_1106_run_failed_before_planning_writes_its_report() {
    let files = orders();
    let ops = FileOps::new();
    files
        .write(&Path::new(ROOT).join("project.toml"), b"name = \n")
        .unwrap();
    let outcome = run(&files, &["run", "--json"], &ops);
    assert_ne!(outcome.exit, 0, "{outcome:?}");
    let events = outcome.events();
    let run_id = events[0]["run_id"].as_str().unwrap();
    let report = report(&files, run_id);
    let code = &outcome.of("diagnostic")[0]["code"];
    assert_eq!(report["status"], "failed");
    assert_eq!(&report["error_code"], code);
    assert_eq!(&report["not_published"], code);
    assert!(report.get("plan_id").is_none());
    assert_eq!(report["models"], json!([]));
}

#[test]
fn mg_req_1106_other_commands_write_no_report() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["validate", "--json"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert!(
        outcome
            .events()
            .iter()
            .all(|event| event.get("actor").is_none())
    );
    assert!(!files.exists(&Path::new(ROOT).join(".mergus")).unwrap());
}
