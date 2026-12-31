//! MG-REQ-0748, MG-REQ-0750 and MG-REQ-1227: `mergus schedule` and its subcommands.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

use super::ops::{FileOps, run_full};
use super::{OPS_DATABASE, Outcome, ROOT, Setup, extended, mergus, project, work};

const SCHEDULED: &str = "name = \"sales\"\n\
    [environments.staging.warehouse]\nlocation = \"/srv/staging\"\n\
    [environments.dev-ana]\n\
    [[triggers]]\nname = \"weekday_morning\"\ncron = \"0 6 * * 1-5\"\n\
    [[triggers]]\nname = \"new_orders\"\nsource = \"orders\"\nevery = \"5 minutes\"\n";

fn scheduled() -> SimFileSystem {
    project(&[
        ("code/project.toml", SCHEDULED),
        (
            "code/sources/orders.toml",
            "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\nincremental = \"at\"\n",
        ),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", "SELECT 1 AS id"),
    ])
}

/// Runs `mergus <args>` with the operations `ops`, which keep the state of the schedule.
fn keeping(files: &SimFileSystem, ops: &FileOps, args: &[&str]) -> Outcome {
    let database = extended();
    run_full(files, args, (ops, &database), 7)
}

/// The one document `schedule status --json` printed.
fn status(files: &SimFileSystem, ops: &FileOps, env: &str) -> Value {
    let args = ["schedule", "status", "--env", env, "--json"];
    let outcome = keeping(files, ops, &args);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(outcome.stdout.lines().count(), 1, "{outcome:?}");
    serde_json::from_str(&outcome.stdout).unwrap()
}

// size: one scenario: status, pause, status, resume and its idempotency key, in order
#[test]
fn mg_req_0750_schedule_status_pause_resume() {
    let (files, ops) = (scheduled(), FileOps::new());
    let document = status(&files, &ops, "prod");
    assert_eq!(document["contract"], "mergus_schedule");
    assert_eq!(document["contract_version"], 1);
    assert_eq!(document["environment"], "prod");
    assert_eq!(document["scheduler_running"], false);
    assert_eq!(document["paused"], false);
    assert_eq!(document["failed_runs"], 0);
    assert!(document.get("paused_reason").is_none());
    assert!(document.get("lease").is_none());
    assert!(document.get("pending").is_none());
    let triggers = document["triggers"].as_array().unwrap();
    let names: Vec<&str> = triggers
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["new_orders", "weekday_morning"]);
    assert_eq!(triggers[0]["kind"], "source");
    assert_eq!(triggers[1]["kind"], "cron");
    assert!(
        triggers[1]["next_at"]
            .as_str()
            .unwrap()
            .ends_with("T06:00:00.000Z")
    );
    assert_eq!(document["tables"], serde_json::json!([]));
    // `pause` and `resume` change the state with no scheduler running.
    let paused = keeping(&files, &ops, &["schedule", "pause"]);
    assert_eq!(paused.exit, 0, "{paused:?}");
    assert_eq!(paused.stdout, "the schedule of `prod` is paused\n");
    let document = status(&files, &ops, "prod");
    assert_eq!(document["paused"], true);
    assert_eq!(
        document["paused_reason"],
        "paused by `mergus schedule pause`"
    );
    // Staging has its own schedule.
    assert_eq!(status(&files, &ops, "staging")["paused"], false);
    let resumed = keeping(
        &files,
        &ops,
        &["schedule", "resume", "--idempotency-key", "k1"],
    );
    assert_eq!(resumed.exit, 0, "{resumed:?}");
    assert_eq!(status(&files, &ops, "prod")["paused"], false);
    // The same key replays the first result and changes nothing.
    keeping(&files, &ops, &["schedule", "pause"]);
    let replayed = keeping(
        &files,
        &ops,
        &["schedule", "resume", "--idempotency-key", "k1"],
    );
    assert_eq!(replayed.stdout, resumed.stdout);
    assert_eq!(status(&files, &ops, "prod")["paused"], true);
    // Without `--json`, one line per fact.
    let human = keeping(&files, &ops, &["schedule", "status"]);
    assert!(
        human
            .stdout
            .contains("paused: paused by `mergus schedule pause`"),
        "{human:?}"
    );
    assert!(
        human.stdout.contains("trigger weekday_morning (cron)"),
        "{human:?}"
    );
}

#[test]
fn mg_req_1227_dev_not_scheduled() {
    let files = scheduled();
    for command in [
        &["schedule", "--env", "dev-ana"][..],
        &["schedule", "status", "--env", "dev-ana"],
        &["schedule", "pause", "--env", "dev-ana"],
        &["schedule", "resume", "--env", "dev-ana"],
    ] {
        let outcome = mergus(&files, command);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        assert!(outcome.stderr.contains("MG-0716"), "{outcome:?}");
    }
    let undeclared = mergus(&files, &["schedule", "status", "--env", "qa"]);
    assert_eq!(undeclared.exit, 1);
    assert!(undeclared.stderr.contains("MG-1201"), "{undeclared:?}");
}

#[test]
fn mg_req_0748_schedule_prints_only_its_runs() {
    let files = scheduled();
    let random = mergus_sim::SimRandom::new(7);
    let args = ["schedule", "--json"];
    let setup = Setup {
        files: &files,
        cwd: ROOT,
        args: &args,
        vars: &[],
        random: &random,
        seed: 7,
        input: None,
        terminal: false,
    };
    // Ctrl-C before the first tick: no run started, nothing of its own printed, exit 0.
    let stopped = setup.run_cancelled(&*OPS_DATABASE);
    assert_eq!(stopped.exit, 0, "{stopped:?}");
    assert_eq!(stopped.stdout, "");
    // A second scheduler stops with MG-0717 as any command that fails.
    let lock = work("schedule/prod.lock");
    files.create_dir_all(lock.parent().unwrap()).unwrap();
    let held = files.lock(&lock).unwrap().unwrap();
    files.write(&lock, b"beta 99\n").unwrap();
    let refused = setup.run_cancelled(&*OPS_DATABASE);
    assert_eq!(refused.exit, 1, "{refused:?}");
    let types: Vec<String> = refused
        .events()
        .iter()
        .map(|event| event["type"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(types, ["run_started", "diagnostic", "run_finished"]);
    assert_eq!(refused.of("diagnostic")[0]["code"], "MG-0717");
    assert!(refused.stdout.contains("beta"), "{refused:?}");
    drop(held);
}

#[test]
fn mg_req_0731_fresh_on_a_table_without_raw_warns() {
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/gold/sales/calendar.model.yaml",
            "pauta: 1\nname: gold.sales.calendar\ncode: {duckdb: calendar.sql}\n\
             columns: {day: int32}\n",
        ),
        ("code/models/gold/sales/calendar.sql", "SELECT 1 AS day"),
        (
            "code/models/gold/sales/mergus.toml",
            "[calendar]\nfresh = \"1 day\"\n",
        ),
    ]);
    let outcome = mergus(&files, &["validate", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let warning = &outcome.of("diagnostic")[0];
    assert_eq!(warning["code"], "MG-0718");
    assert_eq!(warning["severity"], "warning");
    assert_eq!(
        warning["location"]["file"],
        "code/models/gold/sales/calendar.sql"
    );
}

// size: one scenario: `validate`, `status` and `schedule status` on one project without Python
#[test]
fn mg_req_0731_fresh_without_python_says_so() {
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/stg_forecast.model.yaml",
            "pauta: 1\nname: intermediate.stg_forecast\n\
             code: {python: {file: stg_forecast.py, function: stg_forecast}}\n\
             columns: {id: int64}\n",
        ),
        (
            "code/models/stg_forecast.py",
            "def stg_forecast():\n    return None\n",
        ),
        (
            "code/models/gold/sales/forecast.model.yaml",
            "pauta: 1\nname: gold.sales.forecast\n\
             inputs: {stg_forecast: intermediate.stg_forecast}\ncode: {duckdb: forecast.sql}\n\
             columns: {id: int64}\n",
        ),
        (
            "code/models/gold/sales/forecast.sql",
            "SELECT * FROM stg_forecast",
        ),
        (
            "code/models/gold/sales/mergus.toml",
            "[forecast]\nfresh = \"1 day\"\n",
        ),
    ]);
    let outcome = mergus(&files, &["validate", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    let codes: Vec<&str> = diagnostics
        .iter()
        .filter_map(|found| found["code"].as_str())
        .collect();
    // Without a Python for the Polars steps, a table whose lineage passes through a `.py` model is
    // not judged: the warning says so, and `MG-0718` is not given for it (MG-REQ-0731.5).
    assert!(codes.contains(&"MG-0719"), "{outcome:?}");
    assert!(!codes.contains(&"MG-0718"), "{outcome:?}");
    let warning = diagnostics
        .iter()
        .find(|found| found["code"] == "MG-0719")
        .unwrap();
    assert_eq!(warning["severity"], "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains("run `mergus python install`"),
        "{warning}"
    );
    // `status` prints its document alone, and the warning for a person beside it.
    let gold = "name = \"sales\"\n[warehouse]\nlocation = \"/srv/gold\"\n";
    files
        .write(&Path::new(ROOT).join("code/project.toml"), gold.as_bytes())
        .unwrap();
    super::ops::status::publish(&files);
    for json in [false, true] {
        let args: &[&str] = if json {
            &["status", "--json"]
        } else {
            &["status"]
        };
        let status = mergus(&files, args);
        assert_eq!(status.exit, 0, "{status:?}");
        assert!(status.stderr.contains("MG-0719"), "{status:?}");
        assert!(!status.stdout.contains("MG-0719"), "{status:?}");
        if json {
            assert_eq!(status.stdout.lines().count(), 1, "{status:?}");
        }
    }
    // `schedule status` prints its document alone, and the warning for a person.
    let status = mergus(&files, &["schedule", "status", "--json"]);
    assert_eq!(status.exit, 0, "{status:?}");
    assert_eq!(status.stdout.lines().count(), 1, "{status:?}");
    assert!(status.stderr.contains("MG-0719"), "{status:?}");
}

#[test]
fn mg_req_0750_a_cron_with_no_time_shows_never() {
    let files = project(&[(
        "code/project.toml",
        "name = \"sales\"\n[[triggers]]\nname = \"leap\"\ncron = \"0 0 30 2 *\"\n",
    )]);
    let document = status(&files, &FileOps::new(), "prod");
    let trigger = &document["triggers"][0];
    assert_eq!(trigger["name"], "leap");
    assert!(trigger.get("next_at").is_none(), "{document}");
    let human = mergus(&files, &["schedule", "status"]);
    assert!(
        human.stdout.contains("trigger leap (cron): next never"),
        "{human:?}"
    );
}
