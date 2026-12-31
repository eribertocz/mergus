//! MG-REQ-0680: `mergus preview` on simulated files and a DuckDB in memory.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::{SimFileSystem, WrittenModel};
use serde_json::Value;

use super::run::{orders, run_on_duckdb};
use super::{Outcome, PROJECT, ROOT, declare, project, work};

/// The text of the first value of the result of `outcome`.
fn first(outcome: &Outcome) -> Value {
    let preview = &outcome.of("run_finished")[0]["result"]["preview"];
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    preview["untrusted_rows"][0][0]["text"].clone()
}

/// The steps of the model `one` whose results the previews keep.
fn kept_steps(files: &SimFileSystem) -> Vec<String> {
    let path = work("previews/intermediate.one.json");
    let kept: Value = serde_json::from_slice(&files.read(&path).unwrap()).unwrap();
    kept.as_object().unwrap().keys().cloned().collect()
}

/// The project of the one model `intermediate.one`, whose column is `column`.
fn one(column: &str, sql: &str) -> SimFileSystem {
    let files = project(&[("code/project.toml", PROJECT)]);
    let model = WrittenModel::sql("intermediate.one", &[], &[column], sql);
    declare(&files, &[model]);
    files
}

#[test]
fn mg_req_0680_1_the_result_of_the_model_has_the_types_of_a_run() {
    let days = "WITH days AS (SELECT INTERVAL 2 DAY AS found) SELECT found FROM days";
    let shown = days.replace("SELECT found", "SELECT CAST(found AS VARCHAR) AS found");
    let files = one("found: string", &shown);
    let step = run_on_duckdb(
        &files,
        &["preview", "intermediate.one", "--step", "days", "--json"],
    );
    assert_eq!(first(&step), "2 days");
    let files = one("found: string", days);
    // A run refuses an interval as a column of a model, and so does the preview of the last step.
    for args in [
        ["run", "--json"].as_slice(),
        &["preview", "intermediate.one", "--json"],
    ] {
        let outcome = run_on_duckdb(&files, args);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        let found = outcome.of("diagnostic");
        assert_eq!(found[0]["code"], "MG-0661", "{outcome:?}");
        assert_eq!(found[0]["rule"], "T205", "{outcome:?}");
    }
    // A list is a type of Pauta.
    let files = one("found: {list: int32}", "SELECT [1, 2] AS found");
    let list = run_on_duckdb(&files, &["preview", "intermediate.one", "--json"]);
    assert_eq!(first(&list), "[1, 2]");
}

#[test]
fn mg_req_0680_a_preview_reads_the_result_a_run_left() {
    // How many results a preview of the model keeps, after a run or not.
    let kept = |after_run: bool| {
        let files = orders();
        if after_run {
            assert_eq!(run_on_duckdb(&files, &["run", "--json"]).exit, 0);
        }
        let outcome = run_on_duckdb(&files, &["preview", "intermediate.orders_count", "--json"]);
        assert_eq!(first(&outcome), "3");
        let folder = work("previews/intermediate.orders_count");
        files.list_dir(&folder).unwrap().len()
    };
    // The model and the one it reads; after a run, only the model.
    assert_eq!((kept(false), kept(true)), (2, 1));
}

#[test]
fn mg_req_0680_3_a_result_shown_as_text_is_not_kept() {
    let sql = "WITH base AS (SELECT 1 AS id), ids AS (SELECT INTERVAL 1 DAY AS found FROM base) \
               SELECT count(*) AS n FROM ids";
    let files = one("\"n\": int64", sql);
    let step = run_on_duckdb(
        &files,
        &["preview", "intermediate.one", "--step", "ids", "--json"],
    );
    assert_eq!(first(&step), "1 day");
    assert_eq!(kept_steps(&files), ["base"]);
}

#[test]
fn mg_req_0680_3_the_results_of_the_other_steps_stay() {
    let sql = "WITH base AS (SELECT 1 AS id), more AS (SELECT id + 1 AS id FROM base) \
               SELECT id + 1 AS id FROM more";
    let files = one("id: int32", sql);
    let kept = |step: &str| {
        let outcome = run_on_duckdb(
            &files,
            &["preview", "intermediate.one", "--step", step, "--json"],
        );
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        kept_steps(&files)
    };
    assert_eq!(
        kept("intermediate.one"),
        ["base", "intermediate.one", "more"]
    );
    assert_eq!(kept("base"), ["base", "intermediate.one", "more"]);
    // A step the model no longer has is not kept.
    let path = Path::new(ROOT).join("code/models/one.sql");
    let renamed = sql.replace("more", "other");
    files.write(&path, renamed.as_bytes()).unwrap();
    assert_eq!(kept("base"), ["base", "intermediate.one"]);
}
