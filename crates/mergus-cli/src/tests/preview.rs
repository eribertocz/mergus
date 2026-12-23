//! MG-REQ-0680: `mergus preview` on simulated files and a DuckDB in memory.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

use super::run::{orders, run_on_duckdb};
use super::{Outcome, PROJECT, ROOT, project};

/// The text of the first value of the result of `outcome`.
fn first(outcome: &Outcome) -> Value {
    let preview = &outcome.of("run_finished")[0]["result"]["preview"];
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    preview["untrusted_rows"][0][0]["text"].clone()
}

/// The steps of the model `one` whose results the previews keep.
fn kept_steps(files: &SimFileSystem) -> Vec<String> {
    let path = Path::new(ROOT).join(".mergus/work/previews/one.json");
    let kept: Value = serde_json::from_slice(&files.read(&path).unwrap()).unwrap();
    kept.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn mg_req_0680_3_a_changed_macro_is_a_change_of_the_steps_that_call_it() {
    let files = project(&[
        ("project.toml", PROJECT),
        ("macros/grown.sql", "CREATE MACRO grown(a) AS a + 1;"),
        ("models/one.sql", "SELECT grown(1) AS id"),
    ]);
    // The preview of the model, and the fingerprint of the result kept for its step.
    let previewed = || {
        let value = first(&run_on_duckdb(&files, &["preview", "one", "--json"]));
        let path = Path::new(ROOT).join(".mergus/work/previews/one.json");
        (value, files.read(&path).unwrap())
    };
    let macros = Path::new(ROOT).join("macros");
    let before = previewed();
    assert_eq!(before.0, "2");
    // A macro no step calls is not a change of any.
    let unused = b"CREATE MACRO unused(a) AS a;";
    files.write(&macros.join("unused.sql"), unused).unwrap();
    assert_eq!(previewed(), before);
    let changed = b"CREATE MACRO grown(a) AS a + 10;";
    files.write(&macros.join("grown.sql"), changed).unwrap();
    let after = previewed();
    assert_eq!(after.0, "11");
    assert_ne!(after.1, before.1);
}

#[test]
fn mg_req_0680_1_the_result_of_the_model_has_the_types_of_a_run() {
    let list = "WITH ids AS (SELECT [1, 2] AS found) SELECT found FROM ids";
    let files = project(&[("project.toml", PROJECT), ("models/one.sql", list)]);
    let step = run_on_duckdb(&files, &["preview", "one", "--step", "ids", "--json"]);
    assert_eq!(first(&step), "[1, 2]");
    // A run refuses a list as a column of a model, and so does the preview of the last step.
    for args in [["run", "--json"].as_slice(), &["preview", "one", "--json"]] {
        let outcome = run_on_duckdb(&files, args);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        let found = outcome.of("diagnostic");
        assert_eq!(found[0]["code"], "MG-0657", "{outcome:?}");
    }
}

#[test]
fn mg_req_0680_a_preview_reads_the_result_a_run_left() {
    // How many results a preview of the model keeps, after a run or not.
    let kept = |after_run: bool| {
        let files = orders();
        if after_run {
            assert_eq!(run_on_duckdb(&files, &["run", "--json"]).exit, 0);
        }
        let outcome = run_on_duckdb(&files, &["preview", "orders_count", "--json"]);
        assert_eq!(first(&outcome), "3");
        let folder = Path::new(ROOT).join(".mergus/work/previews/orders_count");
        files.list_dir(&folder).unwrap().len()
    };
    // The model and the one it reads; after a run, only the model.
    assert_eq!((kept(false), kept(true)), (2, 1));
}

#[test]
fn mg_req_0680_3_a_result_shown_as_text_is_not_kept() {
    let sql = "WITH base AS (SELECT 1 AS id), ids AS (SELECT [id] AS found FROM base) \
               SELECT len(found) AS n FROM ids";
    let files = project(&[("project.toml", PROJECT), ("models/one.sql", sql)]);
    let step = run_on_duckdb(&files, &["preview", "one", "--step", "ids", "--json"]);
    assert_eq!(first(&step), "[1]");
    assert_eq!(kept_steps(&files), ["base"]);
}

#[test]
fn mg_req_0680_3_the_results_of_the_other_steps_stay() {
    let sql = "WITH base AS (SELECT 1 AS id), more AS (SELECT id + 1 AS id FROM base) \
               SELECT id + 1 AS id FROM more";
    let files = project(&[("project.toml", PROJECT), ("models/one.sql", sql)]);
    let kept = |step: &str| {
        let outcome = run_on_duckdb(&files, &["preview", "one", "--step", step, "--json"]);
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        kept_steps(&files)
    };
    assert_eq!(kept("_step3"), ["base", "more", "one"]);
    assert_eq!(kept("base"), ["base", "more", "one"]);
    // A step the model no longer has is not kept.
    let path = Path::new(ROOT).join("models/one.sql");
    let renamed = sql.replace("more", "other");
    files.write(&path, renamed.as_bytes()).unwrap();
    assert_eq!(kept("base"), ["base", "one"]);
}
