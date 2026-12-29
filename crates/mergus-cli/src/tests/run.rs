//! MG-REQ-0710: `mergus run` and `mergus backfill`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealDatabase;
use mergus_sim::{SimFileSystem, SimKeychain, SimRandom};

use super::{NoInput, Outcome, PROJECT, ROOT, Setup, exists, mergus, project};

const STG: &str = "SELECT 1 AS id UNION ALL SELECT 2 AS id UNION ALL SELECT 3 AS id";
const BIG: &str = "SELECT id FROM stg_orders WHERE id > 1";
const COUNT: &str = "SELECT count(*) AS n FROM stg_orders";

/// Three `.sql` models: `stg_orders`, then `orders_big` and `orders_count`, which read it.
pub(crate) fn orders() -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        ("models/stg_orders.sql", STG),
        ("models/orders_big.sql", BIG),
        ("models/orders_count.sql", COUNT),
    ])
}

/// Runs `mergus <args>` in [`ROOT`] of `files` on a real DuckDB in memory.
pub(crate) fn run_on_duckdb(files: &dyn FileSystem, args: &[&str]) -> Outcome {
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let random = SimRandom::new(7);
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_all(None, &SimKeychain::new(), &NoInput, Some(&database))
}

/// The complete candidates of `files`.
fn complete(files: &SimFileSystem) -> usize {
    let folder = Path::new(ROOT).join(".mergus/work/candidates");
    files.list_dir(&folder).map_or(0, |entries| {
        entries
            .iter()
            .filter(|entry| files.exists(&entry.join("complete.json")).unwrap())
            .count()
    })
}

#[test]
fn mg_req_0710_run_executes_into_candidates() {
    let files = orders();
    let outcome = run_on_duckdb(&files, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");

    // Stage 5 ran every step into a complete candidate; nothing is left in scratch.
    let ready = outcome.of("plan_ready");
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0]["steps"].as_array().unwrap().len(), 3);
    assert_eq!(complete(&files), 3);
    let runs = Path::new(ROOT).join(".mergus/work/runs");
    assert!(files.list_dir(&runs).map_or(true, |runs| runs.is_empty()));
    let finished = outcome.of("run_finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["exit_code"], 0);
    assert!(outcome.of("published").is_empty());
    let human = run_on_duckdb(&orders(), &["run"]);
    assert!(human.stdout.contains("3 computed, 0 skipped"), "{human:?}");
    assert!(human.stdout.contains("nothing was published"), "{human:?}");

    step_events(&files, &outcome);

    // Every step succeeded, so the run ends with stage 6, which is skipped: the project
    // declares no `[gold]` and has no gold model, and needs no Ossie model (MG-REQ-0710.3,
    // MG-REQ-0719.5).
    let toml = "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/srv/gold\"\n";
    let declared = orders();
    declared
        .write(&Path::new(ROOT).join("project.toml"), toml.as_bytes())
        .unwrap();
    let skipped = run_on_duckdb(&declared, &["run", "--json"]);
    assert_eq!(skipped.exit, 0, "{skipped:?}");
    assert!(skipped.of("published").is_empty(), "{skipped:?}");

    // A second run reuses every candidate, and a `skip` step has no step events.
    let again = run_on_duckdb(&files, &["run", "--json"]);
    assert_eq!(again.exit, 0, "{again:?}");
    assert!(again.of("published").is_empty(), "{again:?}");
    assert!(again.of("step_started").is_empty(), "{again:?}");
    assert!(again.of("step_finished").is_empty(), "{again:?}");
    let human = run_on_duckdb(&files, &["run"]);
    let summary = "0 computed, 3 skipped; nothing was published";
    assert!(human.stdout.contains(summary), "{human:?}");
}

/// Each computed step of `outcome` has `step_started` then `step_finished`, with its
/// fingerprint, its engine, its rows and the size of its candidate's rows file
/// (MG-REQ-0710.2).
fn step_events(files: &SimFileSystem, outcome: &Outcome) {
    let started = outcome.of("step_started");
    let finished = outcome.of("step_finished");
    assert_eq!((started.len(), finished.len()), (3, 3), "{outcome:?}");
    let rows = [("orders_big", 2), ("orders_count", 1), ("stg_orders", 3)];
    for (model, count) in rows {
        let start = started.iter().find(|e| e["model"] == model).unwrap();
        let end = finished.iter().find(|e| e["model"] == model).unwrap();
        let id = start["step_id"].as_str().unwrap();
        assert_eq!(end["step_id"], id);
        assert_eq!(start["engine"], "duckdb");
        assert!(start["sequence"].as_i64() < end["sequence"].as_i64());
        assert_eq!(end["status"], "succeeded");
        assert_eq!(end["rows"], count);
        let result = Path::new(ROOT)
            .join(".mergus/work/candidates")
            .join(id)
            .join("result.arrow");
        let size = files.read(&result).unwrap().len();
        assert_eq!(end["bytes"], size, "{model}");
        assert!(end["duration_ms"].is_i64());
    }
    let last_step = finished.iter().filter_map(|e| e["sequence"].as_i64()).max();
    let run_end = outcome.of("run_finished")[0]["sequence"].as_i64();
    assert!(last_step < run_end);
}

#[test]
fn mg_req_0710_project_error_executes_nothing() {
    let files = project(&[
        ("project.toml", "name = \"sales\"\nnmae = \"x\"\n"),
        ("models/stg_orders.sql", STG),
    ]);
    let outcome = run_on_duckdb(&files, &["run", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert!(outcome.of("plan_ready").is_empty());
    assert!(!exists(&files, ".mergus/work"));
}

#[test]
fn mg_req_0710_failing_step_exits_with_its_code() {
    let files = project(&[
        ("project.toml", PROJECT),
        ("models/stg_orders.sql", STG),
        (
            "models/orders_bad.sql",
            "SELECT CAST('x' AS INTEGER) AS n FROM stg_orders",
        ),
    ]);
    let outcome = run_on_duckdb(&files, &["run", "--json"]);
    assert_ne!(outcome.exit, 0, "{outcome:?}");
    let finished = outcome.of("run_finished");
    assert_eq!(finished[0]["exit_code"], outcome.exit);
    assert_eq!(outcome.of("diagnostic").len(), 1, "{outcome:?}");
    // The step that succeeded keeps its candidate.
    assert_eq!(complete(&files), 1);
}

/// A source of `erp` with one copied table.
const ERP: &str = "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n";

#[test]
fn mg_req_0704_raw_without_a_zone_is_a_validation_error() {
    let raw_only = "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"/srv/raw\"\n";
    let cases = [(PROJECT, "`[raw]`"), (raw_only, "`[ops]`")];
    for (project_toml, missing) in cases {
        let files = project(&[
            ("project.toml", project_toml),
            ("sources/erp.toml", ERP),
            ("models/stg_orders.sql", "SELECT * FROM raw.erp__orders"),
        ]);
        let outcome = run_on_duckdb(&files, &["run", "--json"]);
        assert_eq!(outcome.exit, 1, "{missing}: {outcome:?}");
        let diagnostics = outcome.of("diagnostic");
        assert_eq!(diagnostics.len(), 1, "{missing}: {outcome:?}");
        assert_eq!(diagnostics[0]["code"], "MG-0709", "{missing}: {outcome:?}");
        let message = diagnostics[0]["message"].as_str().unwrap();
        assert!(message.contains(missing), "{missing}: {message}");
        assert!(outcome.of("step_started").is_empty(), "{outcome:?}");
        assert_eq!(complete(&files), 0);
    }
}

#[test]
fn mg_req_0526_a_run_that_stores_no_intermediate_leaves_raw_alone() {
    // A raw catalog inside the project is refused when it is opened (MG-REQ-0515.2).
    let refused = "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"/work/sales/raw\"\n";
    let run = |options: &str| {
        let files = project(&[
            ("project.toml", refused),
            ("models/one.sql", "SELECT 1 AS id"),
            ("models/mergus.toml", options),
        ]);
        run_on_duckdb(&files, &["run", "--json"])
    };
    let outcome = run("[one]\nmaterialize = false\n");
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let stored = run("[one]\nmaterialize = true\n");
    assert_eq!(stored.exit, 1, "{stored:?}");
    assert_eq!(stored.of("diagnostic")[0]["code"], "MG-0502", "{stored:?}");
}

#[test]
fn mg_req_0680_a_preview_needs_no_raw_zone_when_nothing_reads_it() {
    let ops_only = "name = \"sales\"\n[ops]\nprofile = \"local\"\nlocation = \"/srv/ops\"\n";
    let files = project(&[
        ("project.toml", ops_only),
        ("models/one.sql", "SELECT 1 AS id"),
    ]);
    let outcome = run_on_duckdb(&files, &["preview", "one", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
}

#[test]
fn mg_req_0704_a_source_no_model_reads_is_not_extracted() {
    // A source no selected model reads needs no extraction: the run executes.
    let files = project(&[
        ("project.toml", PROJECT),
        ("sources/erp.toml", ERP),
        ("models/stg_orders.sql", STG),
    ]);
    let outcome = run_on_duckdb(&files, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(complete(&files), 1);
}

#[test]
fn mg_req_0617_no_interpreter_is_mg_0629() {
    let polars = "import polars as pl\n\n\ndef orders() -> pl.DataFrame:\n    \
                  return pl.DataFrame({\"id\": [1]})\n";
    let toml = format!("{PROJECT}[python]\ninterpreter = \"tools/python\"\n");
    let files = project(&[("project.toml", &toml), ("models/orders.py", polars)]);
    let outcome = run_on_duckdb(&files, &["run", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], "MG-0629", "{outcome:?}");
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(
        message.contains("`[python] interpreter` `tools/python` cannot run the Polars steps"),
        "{message}"
    );
    assert!(
        message.contains("remove `[python] interpreter` to use the environment Mergus manages"),
        "{message}"
    );
    assert!(outcome.of("step_started").is_empty(), "{outcome:?}");
    assert_eq!(complete(&files), 0);
}

#[test]
fn mg_req_0710_backfill_needs_partition_by() {
    let files = orders();
    let outcome = run_on_duckdb(&files, &["backfill", "stg_orders", "--from", "2026-01-01"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert!(outcome.stderr.contains("MG-06"), "{outcome:?}");
    assert_eq!(complete(&files), 0);
}

#[test]
fn mg_req_0710_backfill_rejects_a_date_that_is_not_one() {
    let files = orders();
    let outcome = run_on_duckdb(&files, &["backfill", "stg_orders", "--from", "2026-13-01"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert!(outcome.stderr.contains("MG-0706"), "{outcome:?}");
}

#[test]
fn mg_req_0710_run_without_duckdb_executes_nothing() {
    let files = orders();
    let outcome = mergus(&files, &["run"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert!(outcome.stderr.contains("MG-0707"), "{outcome:?}");
    assert!(!exists(&files, ".mergus/work"));
}

#[test]
fn mg_req_0718_run_stops_at_limit_without_publishing() {
    let files = orders();
    let outcome = run_on_duckdb(&files, &["run", "--json", "--max-rows-written", "2"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], "MG-0705");
    assert!(outcome.of("published").is_empty());
    // The finalizer ran: nothing is left in scratch, and the stopped step left no candidate.
    let runs = Path::new(ROOT).join(".mergus/work/runs");
    assert!(files.list_dir(&runs).map_or(true, |runs| runs.is_empty()));
    assert!(complete(&files) < 3);
}

#[test]
fn mg_req_0718_invalid_limit_is_an_invalid_command_line() {
    let files = orders();
    for args in [
        &["run", "--json", "--max-wall-time", "30d"][..],
        &["run", "--json", "--max-rows-written", "0"],
        &[
            "backfill",
            "stg_orders",
            "--from",
            "2026-01-01",
            "--json",
            "--max-bytes-scanned",
            "1e3",
        ],
    ] {
        let outcome = run_on_duckdb(&files, args);
        assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
        assert!(outcome.of("run_started").is_empty(), "{outcome:?}");
        assert_eq!(outcome.of("diagnostic")[0]["code"], "MG-1301");
    }
}

#[test]
fn mg_req_0718_project_limit_and_flag_take_the_smaller() {
    let files = orders();
    let toml = "name = \"sales\"\n[limits]\nrows_written = 2\n";
    files
        .write(&Path::new(ROOT).join("project.toml"), toml.as_bytes())
        .unwrap();
    let stopped = run_on_duckdb(&files, &["run", "--json", "--max-rows-written", "1000"]);
    assert_eq!(stopped.exit, 1, "{stopped:?}");
    assert_eq!(stopped.of("diagnostic")[0]["code"], "MG-0705");

    let toml = "name = \"sales\"\n[limits]\nrows_written = 1000\nwall_time = \"2 hours\"\n";
    files
        .write(&Path::new(ROOT).join("project.toml"), toml.as_bytes())
        .unwrap();
    let ran = run_on_duckdb(&files, &["run", "--json"]);
    assert_eq!(ran.exit, 0, "{ran:?}");
}
