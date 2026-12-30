//! MG-REQ-0711: `plan`, `ls`, `why` and `explain` see what a `.py` model reads as the run does,
//! in a project whose models read one another whatever their language, with the real binary,
//! the real Python child, `polars` and real DuckDB files. The tests skip as those of
//! [`crate::polars_inputs_run`] do.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::{Value, json};

use crate::macros_run::{differ, planned};
use crate::new_rows_run::{actions, gold_model, in_shop, shop_source, succeeded};
use crate::parameters_run::computed;
use crate::polars_inputs_run::{append, model, project, refused, result, rows};
use crate::support::{has_extensions, mergus, new_project, work_of, write};

/// A project whose models read one another in both languages, each file before or after those
/// it reads: `zbase.sql`, `lazy.py`, `after.sql`, `both.py`; `apart.sql` reads none of them.
#[cfg(test)]
fn mixed(name: &str) -> Option<PathBuf> {
    let root = project(name)?;
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10), (2, 20)",
        ],
    );
    model(&root, "zbase.sql", "SELECT id FROM raw.seed__codes");
    let lazy = "import polars as pl\n\n\ndef lazy(zbase, shop__orders):\n    \
                return pl.concat([zbase, shop__orders.select(id=\"order_id\")])\n";
    model(&root, "lazy.py", lazy);
    model(&root, "after.sql", "SELECT id * 10 AS id FROM lazy");
    let both = "import polars as pl\n\n\ndef both(after, lazy):\n    \
                return pl.concat([after, lazy]).select(pl.col(\"id\").sum())\n";
    model(&root, "both.py", both);
    model(&root, "apart.sql", "SELECT 1 AS one");
    Some(root)
}

/// The steps of the plan `mergus <args>` makes of `root`: each model, its inputs and its
/// fingerprint, in order.
#[cfg(test)]
fn steps(root: &Path, args: &[&str]) -> Vec<(String, Value, Value)> {
    let file = result(root, args)["plan"]["file"].clone();
    let bytes = RealFileSystem.read(&root.join(file.as_str().unwrap()));
    let plan: Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
    let steps = plan["steps"].as_array().unwrap().iter();
    steps
        .map(|step| {
            let model = step["model"].as_str().unwrap().to_owned();
            (model, step["inputs"].clone(), step["fingerprint"].clone())
        })
        .collect()
}

#[test]
fn mg_req_0711_plan_is_the_plan_of_the_run_whatever_the_language() {
    let Some(root) = mixed("polars-plan-is-run") else {
        return;
    };
    // The first run loads: only after it are the tokens of `plan` those of a run.
    succeeded(&root);
    model(
        &root,
        "zbase.sql",
        "SELECT id + 0 AS id FROM raw.seed__codes",
    );
    let planned_steps = steps(&root, &["plan"]);
    let inputs: BTreeMap<&str, &Value> = planned_steps
        .iter()
        .map(|(model, inputs, _)| (model.as_str(), inputs))
        .collect();
    assert_eq!(inputs["lazy"], &json!(["raw.shop__orders", "zbase"]));
    assert_eq!(inputs["after"], &json!(["lazy"]));
    assert_eq!(inputs["both"], &json!(["after", "lazy"]));
    let events = succeeded(&root);
    let order: Vec<String> = planned_steps.iter().map(|step| step.0.clone()).collect();
    let ran: Vec<String> = actions(&events).into_iter().map(|step| step.0).collect();
    assert_eq!(order, ran);
    // The identifier of a step that ran is its fingerprint.
    let ids: BTreeMap<&str, &Value> = events
        .iter()
        .filter(|event| event["type"] == "step_finished")
        .map(|event| (event["model"].as_str().unwrap(), &event["step_id"]))
        .collect();
    assert_eq!(computed(&events), ["after", "both", "lazy", "zbase"]);
    for (model, _, fingerprint) in &planned_steps {
        if model != "apart" {
            assert_eq!(ids[model.as_str()], fingerprint, "{model}");
        }
    }
    // 7, 8 and 1, 2, each once and ten times.
    assert_eq!(rows(&root, &events, "both"), [["198"]]);
}

#[test]
fn mg_req_0711_a_new_row_recomputes_a_polars_model_and_its_readers() {
    let Some(root) = mixed("polars-new-row") else {
        return;
    };
    succeeded(&root);
    assert!(computed(&succeeded(&root)).is_empty());
    let before = planned(&root);
    in_shop(&root, &["INSERT INTO orders VALUES (3, 30)"]);
    let events = succeeded(&root);
    assert_eq!(computed(&events), ["after", "both", "lazy"]);
    assert_eq!(rows(&root, &events, "both"), [["231"]]);
    assert_eq!(differ(&before, &planned(&root)), ["after", "both", "lazy"]);
    assert!(computed(&succeeded(&root)).is_empty());
}

#[test]
fn mg_req_0711_commands_follow_a_polars_model_as_a_sql_one() {
    let Some(root) = mixed("polars-followed") else {
        return;
    };
    succeeded(&root);
    let listed = |selection: &str| -> Vec<String> {
        let models = result(&root, &["ls", selection])["models"].clone();
        let models = models.as_array().unwrap().iter();
        models
            .map(|model| model["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(listed("+lazy"), ["lazy", "zbase"]);
    assert_eq!(listed("+after"), ["after", "lazy", "zbase"]);
    assert_eq!(listed("zbase+"), ["after", "both", "lazy", "zbase"]);
    assert_eq!(listed("lazy+"), ["after", "both", "lazy"]);
    // What a command executes or plans is selected in the same way.
    let selected = steps(&root, &["plan", "+lazy"]);
    let names: Vec<&str> = selected.iter().map(|step| step.0.as_str()).collect();
    assert_eq!(names, ["zbase", "lazy"]);
    let (events, code, stderr) = mergus(&root, &["run", "--json", "zbase+"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(actions(&events).len(), 4, "{events:?}");

    let explained = result(&root, &["explain", "lazy"])["model"].clone();
    assert_eq!(explained["inputs"], json!(["raw.shop__orders", "zbase"]));
    assert_eq!(explained["read_by"], json!(["after", "both"]));
    let explained = result(&root, &["explain", "zbase"])["model"].clone();
    assert_eq!(explained["read_by"], json!(["lazy"]));

    in_shop(&root, &["INSERT INTO orders VALUES (3, 30)"]);
    succeeded(&root);
    let (why, code, stderr) = mergus(&root, &["why", "--json", "lazy"]);
    assert_eq!(code, Some(0), "{why:?}\n{stderr}");
    assert_eq!(why[0]["changed_inputs"], json!(["raw.shop__orders"]));
}

#[test]
fn mg_req_0711_plan_refuses_personal_data_a_polars_model_brings_to_gold() {
    let Some(root) = project("polars-pii") else {
        return;
    };
    shop_source(&root, "key = \"order_id\"\n");
    append(
        &root.join("code/sources").join("shop.toml"),
        "\n[pii]\n\"orders.amount\" = { allow = true, reason = \"a test of the gold gate\" }\n",
    );
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10), (2, 20)",
        ],
    );
    let lazy = "import polars as pl\n\n\ndef lazy(shop__orders):\n    \
                return shop__orders.select(\"order_id\", \"amount\")\n";
    model(&root, "lazy.py", lazy);
    write(&gold_model(&root), "SELECT order_id, amount FROM lazy");
    let planned = refused(&root, &["plan"]);
    assert!(
        planned.iter().all(|(code, _)| code == "MG-1010") && !planned.is_empty(),
        "{planned:?}"
    );
    assert_eq!(planned, refused(&root, &["run"]));
    let plans = work_of(&root).join("plans");
    assert!(!RealFileSystem.exists(&plans).unwrap());
}

#[test]
fn mg_req_0431_a_source_no_run_extracts_is_refused_with_its_code() {
    if !has_extensions() {
        return;
    }
    let root = new_project("source-not-extracted");
    let api = "kind = \"rest\"\nbase_url = \"https://api.invalid\"\n\n[tables.t]\npath = \"/t\"\n";
    write(&root.join("code/sources").join("api.toml"), api);
    model(&root, "m.sql", "SELECT * FROM raw.api__t");
    let expected = "source `api` cannot be reached: this version of Mergus extracts files, \
                    PostgreSQL and DuckDB";
    let found = refused(&root, &["run"]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "MG-0408", "{found:?}");
    assert!(found[0].1.contains(expected), "{found:?}");
}

#[test]
fn mg_req_0681_commands_say_when_no_python_reads_the_polars_models() {
    if !has_extensions() {
        return;
    }
    let root = new_project("polars-no-python");
    let absent = "\n[python]\ninterpreter = '/nonexistent/python3'\n";
    append(&root.join("code/project.toml"), absent);
    model(&root, "zbase.sql", "SELECT 1 AS id");
    model(&root, "lazy.py", "def lazy(zbase):\n    return zbase\n");
    // The list is still given, with why it does not know what `lazy` reads.
    for args in [&["ls", "--json"][..], &["explain", "lazy", "--json"]] {
        let (events, code, stderr) = mergus(&root, args);
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        let warned = events
            .iter()
            .any(|event| event["code"] == "MG-0719" && event["severity"] == "warning");
        assert!(warned, "{args:?}: {events:?}");
    }
    // A selection that names no model is refused before the Python of the steps is looked for.
    let unknown = refused(&root, &["run", "nothing"]);
    assert_eq!(unknown[0].0, "MG-1310", "{unknown:?}");
    // `plan` starts the Python of the steps as `run` does, and fails as it does (MG-REQ-0681).
    let run = refused(&root, &["run"]);
    assert_eq!(run[0].0, "MG-0629");
    assert_eq!(refused(&root, &["plan"]), run);
}
