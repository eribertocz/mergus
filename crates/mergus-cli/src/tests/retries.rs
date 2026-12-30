//! MG-REQ-0736.2 and MG-REQ-0741: `--retries-left` of `run` and `backfill`, and a run that
//! needs no scheduler.

use mergus_ports::{FileSystem, sql};

use super::ops::{FileOps, run_full};
use super::run::{orders, run_on_duckdb};
use super::{extended, project, storing, work};

// size: one option: accepted, refused values, and its place outside the argument hash
#[test]
fn mg_req_0736_retries_left_option() {
    let files = orders();
    for value in ["2", "99999999999"] {
        let run = run_on_duckdb(&files, &["run", "--json", "--retries-left", value]);
        assert_eq!(run.exit, 0, "{run:?}");
    }
    let backfill = run_on_duckdb(
        &files,
        &[
            "backfill",
            "intermediate.stg_orders",
            "--from",
            "2026-01-01",
            "--json",
            "--retries-left",
            "0",
        ],
    );
    assert!(
        backfill
            .of("diagnostic")
            .iter()
            .all(|diagnostic| diagnostic["code"] != "MG-1301"),
        "{backfill:?}"
    );
    // An integer from 0; any other value is an invalid command line (MG-REQ-0297).
    for value in ["-1", "x", "1.5", "", "+2"] {
        let outcome = run_on_duckdb(&files, &["run", "--json", "--retries-left", value]);
        assert_eq!(outcome.exit, 1, "{value}: {outcome:?}");
        assert!(outcome.of("run_started").is_empty(), "{outcome:?}");
        assert_eq!(outcome.of("diagnostic")[0]["code"], "MG-1301");
    }
    // It is not part of the argument hash of MG-REQ-1313: a retry with the same key replays.
    let first = run_on_duckdb(
        &files,
        &[
            "run",
            "--json",
            "--idempotency-key",
            "t1",
            "--retries-left",
            "3",
        ],
    );
    assert_eq!(first.exit, 0, "{first:?}");
    let again = run_on_duckdb(
        &files,
        &[
            "run",
            "--json",
            "--idempotency-key",
            "t1",
            "--retries-left",
            "2",
        ],
    );
    assert_eq!(again, first);
}

#[test]
fn mg_req_0741_run_is_orchestrator_agnostic() {
    let project_toml = "name = \"sales\"\n";
    let files = storing(project(&[
        ("code/project.toml", project_toml),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", "SELECT 1 AS id"),
        (
            "code/models/orders_bad.model.yaml",
            "pauta: 1\nname: intermediate.orders_bad\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_bad.sql}\n\
             columns: {\"n\": int32}\n",
        ),
        (
            "code/models/orders_bad.sql",
            "SELECT CAST('x' AS INTEGER) AS n FROM stg_orders",
        ),
    ]));
    let ops = FileOps::new();
    let database = extended();
    // Started by an orchestrator that retries: only an exit code 3 waits for the retry; this
    // run's own failure alerts with no scheduler (MG-REQ-0741.1).
    let args = ["run", "--json", "--retries-left", "2"];
    let outcome = run_full(&files, &args, (&ops, &database), 7);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert_eq!(outcome.of("run_finished").len(), 1);
    let rows = ops.strings(&sql!("SELECT kind || ' ' || model FROM alerts"));
    assert_eq!(rows, ["run_failed intermediate.orders_bad"], "{outcome:?}");
    // Nothing of a scheduler was needed nor written.
    let schedule = work("schedule");
    assert!(!files.exists(&schedule).unwrap());
}
