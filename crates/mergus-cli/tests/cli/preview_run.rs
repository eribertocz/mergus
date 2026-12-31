//! MG-REQ-0680: `mergus preview` shows any step of a model on all the rows of its inputs, with
//! the real binary on real DuckDB and, when an interpreter with `polars` is found, on Polars. It
//! publishes nothing, and keeps the result of each step until the step or its inputs change.

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

use crate::polars_run::polars_python;
use crate::support::{declare, has_extensions, mergus, new_project, run, work_of, write};

/// A gold model of four steps: the previews keep no result of `lists`, which has a list, and
/// `sums`, which reads it, has not.
const TOTALS: &str = "\
WITH base AS (
SELECT id, part FROM numbers
), lists AS (
SELECT part, list(id ORDER BY id) AS ids, NULL::INTEGER AS none, INTERVAL 1 DAY AS day FROM base GROUP BY part
), sums AS (
SELECT part, CAST(list_sum(ids) AS BIGINT) AS total FROM lists
)
SELECT part, total FROM sums ORDER BY part
";

/// A new project whose model `numbers` has 1000 rows and whose gold model `gold.sales.totals` is
/// [`TOTALS`].
#[cfg(test)]
fn project(name: &str) -> PathBuf {
    let root = new_project(name);
    let numbers = "SELECT range AS id, range % 5 AS part FROM range(1000)";
    let (ids, sums) = (
        ["id: int64", "part: int64"],
        ["part: int64", "total: int64"],
    );
    declare(
        &root,
        &[
            WrittenModel::sql("intermediate.numbers", &[], &ids, numbers),
            WrittenModel::sql(
                "gold.sales.totals",
                &["intermediate.numbers"],
                &sums,
                TOTALS,
            ),
        ],
    );
    root
}

/// The file of the gold model `gold.sales.totals` of `root`.
#[cfg(test)]
fn totals(root: &Path) -> PathBuf {
    root.join("code/models").join("totals.sql")
}

/// The preview `mergus preview` with `args` gives in `root`.
#[cfg(test)]
fn preview(root: &Path, args: &[&str]) -> Value {
    let mut all = vec!["preview", "--json"];
    all.extend(args);
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    events.last().unwrap()["result"]["preview"].clone()
}

/// The one error `mergus preview` with `args` gives in `root`, with exit code 1.
#[cfg(test)]
fn refused(root: &Path, args: &[&str]) -> Value {
    let mut all = vec!["preview", "--json"];
    all.extend(args);
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let errors: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
        .collect();
    assert_eq!(errors.len(), 1, "{events:?}");
    errors[0].clone()
}

/// The run that computed the kept result of each step of the previews of `model`, by step.
#[cfg(test)]
fn computed_by(root: &Path, model: &str) -> serde_json::Map<String, Value> {
    let previews = work_of(root).join("previews");
    let read = |path: &Path| -> Value {
        let bytes = RealFileSystem.read(path).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    let kept = read(&previews.join(format!("{model}.json")));
    let steps = kept.as_object().unwrap().iter();
    steps
        .filter_map(|(step, fingerprint)| {
            let dir = previews.join(model).join(fingerprint.as_str().unwrap());
            let complete = dir.join("complete.json");
            let exists = RealFileSystem.exists(&complete).unwrap();
            exists.then(|| (step.clone(), read(&complete)["run_id"].clone()))
        })
        .collect()
}

#[test]
fn mg_req_0680_preview_step_on_all_rows() {
    let root = project("preview-steps");

    // The last step by default, the same as any other.
    let last = preview(&root, &["gold.sales.totals"]);
    assert_eq!(last["model"], "gold.sales.totals", "{last}");
    assert_eq!(last["step"], "gold.sales.totals", "{last}");
    assert_eq!(last["row_count"], 5, "{last}");
    assert_eq!(last["offset"], 0, "{last}");
    assert_eq!(last["parameters"], json!([]), "{last}");
    assert_eq!(
        last["columns"],
        json!([{"name": "part", "type": "BIGINT"}, {"name": "total", "type": "BIGINT"}])
    );
    let total = |part: i64| 200 * part + 5 * (199 * 200 / 2);
    let expected: Vec<Value> = (0..5)
        .map(|part| json!([{"text": part.to_string()}, {"text": total(part).to_string()}]))
        .collect();
    assert_eq!(last["untrusted_rows"], json!(expected));

    // 1. All the rows are computed, and only those asked for are given.
    let base = preview(&root, &["gold.sales.totals", "--step", "base"]);
    assert_eq!(base["row_count"], 1000, "{base}");
    assert_eq!(base["untrusted_rows"].as_array().unwrap().len(), 100);
    let page = [
        "gold.sales.totals",
        "--step",
        "base",
        "--limit",
        "20",
        "--offset",
        "990",
    ];
    let page = preview(&root, &page);
    assert_eq!(page["row_count"], 1000, "{page}");
    assert_eq!(page["offset"], 990, "{page}");
    assert_eq!(page["untrusted_rows"].as_array().unwrap().len(), 10);

    let unknown = refused(&root, &["gold.sales.totals", "--step", "bases"]);
    assert_eq!(
        unknown["message"],
        "step `bases` does not exist; did you mean `base`?"
    );
    for wrong in [["--limit", "ten"], ["--offset", "1.5"]] {
        let error = refused(&root, &["gold.sales.totals", wrong[0], wrong[1]]);
        assert_eq!(error["code"], "MG-1301", "{error}");
    }
}

#[test]
fn mg_req_0680_a_type_no_run_carries_is_shown_as_the_engine_writes_it() {
    let root = project("preview-types");
    // A type that does not cross between models is shown as the engine names and writes it.
    let lists = preview(&root, &["gold.sales.totals", "--step", "lists"]);
    assert_eq!(
        lists["columns"],
        json!([
            {"name": "part", "type": "BIGINT"},
            {"name": "ids", "type": "BIGINT[]"},
            {"name": "none", "type": "INTEGER"},
            {"name": "day", "type": "INTERVAL"}
        ])
    );
    assert_eq!(lists["row_count"], 5, "{lists}");
    let first = &lists["untrusted_rows"][0];
    let ids = first[1]["text"].as_str().unwrap();
    assert!(ids.starts_with('[') && ids.ends_with(']') && ids.matches(',').count() == 199);
    assert_eq!(first[2], json!({}), "{first}");
    assert_eq!(first[3], json!({"text": "1 day"}), "{first}");
    assert!(!computed_by(&root, "gold.sales.totals").contains_key("lists"));

    // An intermediate model works the same, and nothing is published or left as a candidate.
    assert_eq!(
        preview(&root, &["intermediate.numbers", "--limit", "0"])["row_count"],
        1000
    );
    let work = work_of(&root);
    assert!(!RealFileSystem.exists(&work.join("candidates")).unwrap());
    assert!(!RealFileSystem.exists(&root.join("warehouse")).unwrap());
}

#[test]
fn mg_req_0680_3_a_change_recomputes_only_the_steps_after_it() {
    let root = project("preview-reuse");
    preview(&root, &["gold.sales.totals"]);
    let before = computed_by(&root, "gold.sales.totals");
    let steps: Vec<&String> = before.keys().collect();
    assert_eq!(
        steps,
        ["base", "gold.sales.totals", "intermediate.numbers", "sums"]
    );
    preview(&root, &["gold.sales.totals"]);
    assert_eq!(computed_by(&root, "gold.sales.totals"), before);

    write(
        &totals(&root),
        &TOTALS.replace("AS total FROM", "+ 1 AS total FROM"),
    );
    let changed = preview(&root, &["gold.sales.totals"]);
    assert_eq!(changed["untrusted_rows"][0][1]["text"], "99501");
    let after = computed_by(&root, "gold.sales.totals");
    assert_eq!(after["base"], before["base"]);
    assert_eq!(
        after["intermediate.numbers"],
        before["intermediate.numbers"]
    );
    assert_ne!(after["sums"], before["sums"]);
    assert_ne!(after["gold.sales.totals"], before["gold.sales.totals"]);
}

#[test]
fn mg_req_0680_2_a_failing_step_is_named() {
    let root = project("preview-failing");
    let failing = TOTALS.replace(
        "CAST(list_sum(ids) AS BIGINT)",
        "CAST('x' || CAST(part AS VARCHAR) AS BIGINT)",
    );
    write(&totals(&root), &failing);
    let error = refused(&root, &["gold.sales.totals"]);
    let message = error["message"].as_str().unwrap();
    assert!(
        message.starts_with("model `gold.sales.totals`, step `sums`: "),
        "{message}"
    );
    assert!(message.contains("Could not convert string 'x"), "{message}");
    assert_eq!(error["code"], "MG-0708", "{error}");
    let kept = computed_by(&root, "gold.sales.totals");
    assert!(
        kept.contains_key("base") && !kept.contains_key("gold.sales.totals"),
        "{kept:?}"
    );
    // The steps before it still work.
    assert_eq!(
        preview(&root, &["gold.sales.totals", "--step", "base"])["row_count"],
        1000
    );

    // The engine refuses to prepare a step.
    write(
        &totals(&root),
        &TOTALS.replace("SELECT id, part", "SELECT id, missing"),
    );
    let error = refused(&root, &["gold.sales.totals"]);
    let message = error["message"].as_str().unwrap();
    assert!(message.starts_with("`code/models/totals.sql`"), "{message}");
    assert!(message.contains("missing"), "{message}");
    assert_eq!(error["rule"], "T202", "{error}");
}

#[test]
fn mg_req_0680_raw_is_read_as_the_last_loads_left_it() {
    if !has_extensions() {
        return;
    }
    let root = new_project("preview-raw");
    let sql =
        "WITH big AS (\nSELECT id FROM seed__codes WHERE id > 7\n)\nSELECT id + 1 AS id FROM big\n";
    let (seed, id) = ("raw.seed__codes", ["id: int64"]);
    let codes = WrittenModel::sql("intermediate.codes", &[seed], &id, sql);
    declare(&root, &[WrittenModel::external(seed, &id), codes]);
    let error = refused(&root, &["intermediate.codes", "--step", "big"]);
    assert_eq!(
        error["message"],
        "`code/sources/seed__codes.model.yaml` line 2: nothing was loaded into `raw.seed__codes` yet \
         (Pauta T217)"
    );
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let shown = preview(&root, &["intermediate.codes"]);
    assert_eq!(shown["untrusted_rows"], json!([[{"text": "9"}]]));
}

/// A `.py` model of two steps.
const RATED: &str = r#"import polars as pl


def rated(numbers):
    return numbers.filter(pl.col("id") < 3).with_columns(pl.concat_list("id", "part").alias("both"))


def rates(rated):
    return rated.select(pl.col("id") * 2)
"#;

#[test]
fn mg_req_0680_a_polars_step_is_shown_like_any_other() {
    let root = project("preview-polars");
    let rates = ("rates", RATED);
    let numbers = ["intermediate.numbers"];
    let rates = WrittenModel::python("intermediate.rates", &numbers, &["id: int64"], rates);
    declare(&root, &[rates]);
    let Some(interpreter) = polars_python(&root) else {
        return;
    };
    let toml = root.join("code/project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    write(
        &toml,
        &format!("{text}\n[python]\ninterpreter = '{interpreter}'\n"),
    );
    let rated = preview(&root, &["intermediate.rates", "--step", "rated"]);
    assert_eq!(rated["step"], "rated", "{rated}");
    assert_eq!(
        rated["columns"][2],
        json!({"name": "both", "type": "BIGINT[]"})
    );
    assert_eq!(rated["untrusted_rows"][2][2], json!({"text": "[2, 2]"}));
    let last = preview(&root, &["intermediate.rates"]);
    assert_eq!(last["step"], "rates", "{last}");
    assert_eq!(last["row_count"], 3, "{last}");

    write(
        &root.join("code/models").join("rates.py"),
        &RATED.replace("pl.col(\"id\") * 2", "pl.col(\"none\")"),
    );
    let error = refused(&root, &["intermediate.rates"]);
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("model `intermediate.rates`, step `rates`"),
        "{message}"
    );
}
