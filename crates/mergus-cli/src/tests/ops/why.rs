//! MG-REQ-0740: `mergus why <model>` explains the last decision about a model with the facts
//! behind it, with no scheduler running.

use std::path::Path;

use mergus_ops::OpsSettings;
use mergus_ports::{Database, DatabaseLocation, FileSystem, sql};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

use super::super::run::orders;
use super::super::{Outcome, ROOT, project};
use super::{FileOps, run, run_seeded};

/// The one `mergus_why` document `outcome` printed alone.
fn document(outcome: &Outcome) -> Value {
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(outcome.stdout.lines().count(), 1, "{outcome:?}");
    let document: Value = serde_json::from_str(&outcome.stdout).unwrap();
    assert_eq!(document["contract"], "mergus_why");
    assert_eq!(document["contract_version"], 1);
    document
}

/// `mergus why <model> --json` on the ops database `ops`.
fn why(files: &dyn FileSystem, model: &str, ops: &FileOps) -> Value {
    document(&run(files, &["why", model, "--json"], ops))
}

/// Moves every run of `ops` one hour back, so that the next run is the newest.
fn age_runs(ops: &FileOps) {
    let mut connection = ops.connect(&DatabaseLocation::InMemory).unwrap();
    connection.execute(&sql!("USE ops.ops"), &[]).unwrap();
    connection
        .execute(
            &sql!("UPDATE runs SET started_at = started_at - INTERVAL 1 HOUR"),
            &[],
        )
        .unwrap();
}

/// Writes the schedule state of `prod` with `decisions`.
fn state(files: &dyn FileSystem, decisions: Value) {
    let path = OpsSettings::of_project(Path::new(ROOT), None)
        .dir
        .join("schedule/prod.json");
    files.create_dir_all(path.parent().unwrap()).unwrap();
    let state = json!({"paused": true, "failed_runs": 0, "triggers": {}, "decisions": decisions});
    files.write(&path, state.to_string().as_bytes()).unwrap();
}

// size: one scenario: a manual run, a failed run, then the schedule state's decisions
#[test]
fn mg_req_0740_why_explains_decision() {
    let files = orders();
    let ops = FileOps::new();
    // Nothing decided yet, and the environment never published: no `MG-1206`.
    let nothing = why(&files, "orders_big", &ops);
    assert_eq!(
        nothing,
        json!({"contract": "mergus_why", "contract_version": 1, "environment": "prod",
            "model": "orders_big", "sources": []})
    );
    // A run the state did not start is `manual`; its input computed for the first time
    // changed.
    let first = run(&files, &["run", "--json"], &ops);
    assert_eq!(first.exit, 0, "{first:?}");
    let first_id = first.events()[0]["run_id"].as_str().unwrap().to_owned();
    // `ops.duckdb` is a real file of `ops`; the project's ops directory names it.
    let settings = OpsSettings::of_project(Path::new(ROOT), None);
    files.write(&settings.database(), b"ops").unwrap();
    let ran = why(&files, "orders_big", &ops);
    assert_eq!(ran["decision"], "ran");
    assert_eq!(ran["run_id"], first_id.as_str());
    assert_eq!(ran["reasons"], json!(["manual"]));
    assert_eq!(ran["changed_inputs"], json!(["stg_orders"]));
    // The state's decision about a run it started and saw gives its reasons.
    let reason = "trigger `nightly` fired at its time";
    state(
        &files,
        json!({"orders_big": {"at": "2026-11-22T23:15:00.000Z", "decision": "ran",
            "reasons": [reason], "run_id": first_id}}),
    );
    let scheduled = why(&files, "orders_big", &ops);
    assert_eq!(scheduled["reasons"], json!([reason]));
    assert_eq!(scheduled["changed_inputs"], json!(["stg_orders"]));
    // A newer run whose model fails: `failed` with its error code.
    age_runs(&ops);
    files
        .write(
            &Path::new(ROOT).join("models/boom.sql"),
            b"SELECT error('boom') AS x FROM stg_orders",
        )
        .unwrap();
    let second = run_seeded(&files, &["run", "--json"], &ops, 8);
    assert_eq!(second.exit, 1, "{second:?}");
    let second_id = second.events()[0]["run_id"].as_str().unwrap().to_owned();
    let failed = why(&files, "boom", &ops);
    assert_eq!(failed["decision"], "failed");
    assert_eq!(failed["run_id"], second_id.as_str());
    let error = second
        .of("diagnostic")
        .into_iter()
        .find(|diagnostic| diagnostic["severity"] == "error")
        .unwrap();
    assert_eq!(failed["error_code"], error["code"], "{failed}");
    // Its input, whose result was available, was skipped by it.
    let stg = why(&files, "stg_orders", &ops);
    assert_eq!(stg["decision"], "skipped");
    assert_eq!(stg["run_id"], second_id.as_str());
    state(
        &files,
        json!({"orders_big": {"at": "2026-11-23T01:00:00.000Z", "decision": "waiting",
            "held_by": "pause", "due_at": "2026-11-23T02:00:00.000Z", "run_id": null}}),
    );
    // A newer waiting decision of the state is the last one.
    let waiting = why(&files, "orders_big", &ops);
    assert_eq!(
        waiting,
        json!({"contract": "mergus_why", "contract_version": 1, "environment": "prod",
            "model": "orders_big", "decision": "waiting", "held_by": "pause",
            "due_at": "2026-11-23T02:00:00.000Z", "sources": []})
    );
    // Without `--json`, one line per fact.
    let human = run(&files, &["why", "orders_big"], &ops);
    assert_eq!(human.exit, 0, "{human:?}");
    assert_eq!(
        human.stdout,
        "model: orders_big\ndecision: waiting\nheld by: pause\ndue at: 2026-11-23T02:00:00.000Z\n"
    );
    // An unknown model is the error of `explain`, naming the closest one.
    let unknown = run(&files, &["why", "orders_bgi", "--json"], &ops);
    assert_eq!(unknown.exit, 1, "{unknown:?}");
    let diagnostic = &unknown.of("diagnostic")[0];
    assert_eq!(diagnostic["code"], "MG-1310");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(message.contains("orders_big"), "{message}");
}

/// A published gold model with `fresh` that reads the raw table `erp.orders`.
fn fresh_project() -> SimFileSystem {
    project(&[
        (
            "project.toml",
            "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/srv/gold\"\n",
        ),
        (
            "sources/erp.toml",
            "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\nincremental = \"at\"\n",
        ),
        (
            "models/gold/sales/mergus.toml",
            "[orders]\nfresh = \"1 hour\"\n",
        ),
        (
            "models/gold/sales/orders.sql",
            "SELECT id FROM raw.erp__orders",
        ),
    ])
}

#[test]
fn mg_req_0740_why_prints_freshness_and_sources() {
    let files = fresh_project();
    super::status::publish(&files);
    let ops = FileOps::new();
    let document = why(&files, "orders", &ops);
    assert_eq!(document["fresh"], "1h");
    assert_eq!(document["data_as_of"], "2026-11-22T20:00:00.000Z");
    assert_eq!(
        document["sources"],
        json!([{"source": "erp", "table": "orders"}])
    );
    // Never loaded: no age, and due at once.
    assert!(document.get("age_seconds").is_none(), "{document}");
    assert_eq!(document["decision"], "waiting");
    assert!(document["due_at"].is_string(), "{document}");
}
