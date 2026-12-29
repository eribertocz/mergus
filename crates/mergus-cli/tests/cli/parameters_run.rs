//! MG-REQ-0693 to MG-REQ-0698: the parameters of a project with the real binary on real DuckDB
//! and, when an interpreter with `polars` is found, on Polars: a run computes with the value of
//! `code/project.toml`, a changed one computes again only what reads it, `preview` takes another
//! value, and `ls` lists them.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealClock, RealFileSystem};
use mergus_ports::{Clock, FileSystem};
use serde_json::{Value, json};

use crate::macros_run::{differ, planned};
use crate::new_rows_run::{actions, succeeded};
use crate::polars_run::polars_python;
use crate::support::{has_extensions, mergus, new_project, write};

/// The parameters of the project, and the value of one in the environment `dev`.
const DECLARED: &str = "
[parameters]
min_id = 8
since = 2026-04-01
countries = [\"PE\", \"BO\"]

[environments.staging.parameters]
min_id = 7
";

/// A new project with [`DECLARED`] whose model `kept` reads `min_id`, `doubled` reads `kept`,
/// `dated` reads `since` and `run_date`, and `other` reads no parameter.
#[cfg(test)]
fn project(name: &str) -> PathBuf {
    let root = new_project(name);
    declare(&root, DECLARED);
    for (model, sql) in [
        ("kept", "SELECT id FROM raw.seed__codes WHERE id >= $min_id"),
        ("doubled", "SELECT id * 2 AS id FROM kept"),
        (
            "dated",
            "SELECT $run_date > $since AS late, len($countries) AS n",
        ),
        ("other", "SELECT id FROM raw.seed__codes"),
    ] {
        write(&root.join("code/models").join(format!("{model}.sql")), sql);
    }
    root
}

/// Adds `toml` to the `code/project.toml` of `root`.
#[cfg(test)]
fn declare(root: &Path, toml: &str) {
    let file = root.join("code/project.toml");
    let text = String::from_utf8(RealFileSystem.read(&file).unwrap()).unwrap();
    write(&file, &format!("{text}{toml}"));
}

/// Replaces `from` by `to` in the `code/project.toml` of `root`.
#[cfg(test)]
fn change(root: &Path, from: &str, to: &str) {
    let file = root.join("code/project.toml");
    let text = String::from_utf8(RealFileSystem.read(&file).unwrap()).unwrap();
    assert!(text.contains(from), "{text}");
    write(&file, &text.replacen(from, to, 1));
}

/// The result of the command `args` in `root`, which succeeds.
#[cfg(test)]
fn result(root: &Path, args: &[&str]) -> Value {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(0), "{args:?}: {events:?}\n{stderr}");
    events.last().unwrap()["result"].clone()
}

/// The code and message of the only error of the command `args` in `root`, with exit code 1.
#[cfg(test)]
fn refused(root: &Path, args: &[&str]) -> (String, String) {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(1), "{args:?}: {events:?}\n{stderr}");
    let errors: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
        .collect();
    assert_eq!(errors.len(), 1, "{args:?}: {events:?}");
    let text = |key: &str| errors[0][key].as_str().unwrap().to_owned();
    (text("code"), text("message"))
}

/// The models `events` computes, sorted.
#[cfg(test)]
pub(crate) fn computed(events: &[Value]) -> Vec<String> {
    let steps = actions(events).into_iter();
    let mut found: Vec<String> = steps
        .filter(|(_, action)| action == "compute")
        .map(|(model, _)| model)
        .collect();
    found.sort();
    found
}

/// The UTC day of now, which is the `run_date` of a run that starts now.
#[cfg(test)]
pub(crate) fn today() -> String {
    mergus_ops::day(RealClock::new().now())
}

/// `models`, found by comparing runs of which the first started on `day`: when midnight UTC
/// passed since, `dated`, which reads `run_date`, may be among them for that alone, and is left
/// out. On the same day every model counts, `dated` too.
#[cfg(test)]
pub(crate) fn of_day(day: &str, mut models: Vec<String>) -> Vec<String> {
    if today() != day {
        models.retain(|model| model != "dated");
    }
    models
}

/// The texts of the first column of `preview`.
#[cfg(test)]
fn ids(preview: &Value) -> Vec<String> {
    let rows = preview["untrusted_rows"].as_array().unwrap().iter();
    rows.map(|row| row[0]["text"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn mg_req_0696_a_changed_parameter_recomputes_its_readers_and_no_other() {
    if !has_extensions() {
        return;
    }
    let root = project("parameters-changed");
    let day = today();
    let every = ["dated", "doubled", "kept", "other"];
    assert_eq!(computed(&succeeded(&root)), every);
    let run = || of_day(&day, computed(&succeeded(&root)));
    assert!(run().is_empty());
    let before = planned(&root);
    change(&root, "min_id = 8", "min_id = 7");
    let changed = of_day(&day, differ(&before, &planned(&root)));
    assert_eq!(changed, ["doubled", "kept"]);
    assert_eq!(run(), ["doubled", "kept"]);
    assert!(run().is_empty());
    let shown = result(&root, &["preview", "doubled"]);
    assert_eq!(ids(&shown["preview"]), ["14", "16"]);
}

#[test]
fn mg_req_0697_3_preview_says_the_value_and_its_origin() {
    if !has_extensions() {
        return;
    }
    let root = project("parameters-given");
    // It loads the seed.
    succeeded(&root);
    let shown = |args: &[&str]| {
        let mut all = vec!["preview", "kept"];
        all.extend(args);
        result(&root, &all)["preview"].clone()
    };
    let used =
        |value: &str, origin: &str| json!([{"name": "min_id", "value": value, "origin": origin}]);
    // 3. Each value says where it comes from, and no earlier result is shown for another one.
    let declared = shown(&[]);
    assert_eq!(ids(&declared), ["8"]);
    assert_eq!(declared["parameters"], used("8", "code/project.toml"));
    let given = shown(&["--param", "min_id=1"]);
    assert_eq!(ids(&given), ["7", "8"]);
    assert_eq!(given["parameters"], used("1", "--param"));
    let staging = shown(&["--env", "staging"]);
    assert_eq!(ids(&staging), ["7", "8"]);
    assert_eq!(staging["parameters"], used("7", "environment staging"));
    assert_eq!(ids(&shown(&[])), ["8"]);
}

#[test]
fn mg_req_0697_param_any_number_of_times() {
    if !has_extensions() {
        return;
    }
    let root = project("parameters-many");
    succeeded(&root);
    let args = [
        "preview",
        "dated",
        "--param",
        "since=9999-01-01",
        "--param=countries=['PE']",
    ];
    let dated = result(&root, &args)["preview"].clone();
    let cells = json!([[{"text": "false"}, {"text": "1"}]]);
    assert_eq!(dated["untrusted_rows"], cells);
    let of = |name: &str| {
        let parameters = dated["parameters"].as_array().unwrap().iter();
        let found: Vec<&Value> = parameters.filter(|it| it["name"] == name).collect();
        assert_eq!(found.len(), 1, "{dated}");
        found[0].clone()
    };
    assert_eq!(of("run_date")["origin"], "mergus");
    assert_eq!(of("since")["value"], "\"9999-01-01\"");
    assert_eq!(of("countries")["value"], "[\"PE\"]");
    // A model that reads one through another model.
    let through = result(&root, &["preview", "doubled", "--param", "min_id=1"]);
    assert_eq!(ids(&through["preview"]), ["14", "16"]);
}

#[test]
fn mg_req_0697_param_only_where_nothing_publishes() {
    let root = project("parameters-refused");
    // 1. An unknown name, another type, and what is no value.
    let cases = [
        ("min_ix=1", "MG-0656", "did you mean `min_id`?"),
        (
            "min_id=1.5",
            "MG-0656",
            "`BIGINT`, but the value is a `DOUBLE`",
        ),
        ("min_id=one", "MG-0656", "is not a TOML value"),
        ("min_id", "MG-1301", "`<name>=<value>`"),
    ];
    for (given, code, part) in cases {
        let (found, message) = refused(&root, &["preview", "kept", "--param", given]);
        assert_eq!(found, code, "{given}: {message}");
        assert!(message.contains(part), "{given}: {message}");
    }

    // 2. No command that writes a table takes one.
    let commands: [&[&str]; 3] = [
        &["run"],
        &["backfill", "kept", "--from", "2026-01-01"],
        &["promote", "staging", "--to", "prod"],
    ];
    for command in commands {
        let mut args = command.to_vec();
        args.extend(["--param", "min_id=1"]);
        assert_eq!(refused(&root, &args).0, "MG-1301", "{command:?}");
    }
}

/// Whether `root` has an interpreter with `polars`, set in its configuration.
#[cfg(test)]
fn with_polars(root: &Path) -> bool {
    let Some(interpreter) = polars_python(root) else {
        return false;
    };
    declare(
        root,
        &format!("\n[python]\ninterpreter = '{interpreter}'\n"),
    );
    true
}

/// A `.py` model whose step `big` reads `min_id`, and whose result reads `since` and `big`.
const POLARS: &str = "\
import datetime

import polars as pl


def big(other, min_id: int):
    return other.filter(pl.col(\"id\") >= min_id)


def lazy(big, since: datetime.date):
    return big.with_columns(pl.lit(since).alias(\"since\"))
";

#[test]
fn mg_req_0698_parameters_listed() {
    let root = project("parameters-listed");
    let listed = |args: &[&str]| {
        let mut all = vec!["ls", "--parameters"];
        all.extend(args);
        result(&root, &all)["parameters"]
            .as_array()
            .unwrap()
            .clone()
    };
    let prod = listed(&[]);
    let names: Vec<&str> = prod.iter().map(|it| it["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "run_date",
            "run_time",
            "period_start",
            "period_end",
            "countries",
            "min_id",
            "since"
        ]
    );
    let run_date = json!({
        "name": "run_date", "type": "DATE", "origin": "mergus", "read_by": ["dated"],
        "description": "The date of the run's start time in UTC",
    });
    assert_eq!(prod[0], run_date);
    let min_id = |value: &str, origin: &str| {
        json!({
            "name": "min_id", "type": "BIGINT", "origin": origin, "read_by": ["kept"],
            "value": value,
        })
    };
    assert_eq!(prod[5], min_id("8", "code/project.toml"));
    assert_eq!(
        listed(&["--env", "staging"])[5],
        min_id("7", "environment staging")
    );

    // A `.py` model reads them too.
    write(&root.join("code/models").join("lazy.py"), POLARS);
    if with_polars(&root) {
        assert_eq!(listed(&[])[5]["read_by"], json!(["kept", "lazy"]));
    }
}

#[test]
fn mg_req_0698_parameters_listed_without_the_python() {
    let root = project("parameters-no-python");
    declare(&root, "\n[python]\ninterpreter = '/no/python'\n");
    write(&root.join("code/models").join("lazy.py"), POLARS);
    // The Python that would read `lazy` is not there: a warning says it, and the parameters are
    // listed with the SQL models that read them.
    let (events, code, stderr) = mergus(&root, &["ls", "--parameters", "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let warned: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic")
        .map(|event| &event["code"])
        .collect();
    assert_eq!(warned, ["MG-0719"], "{events:?}");
    let result = &events.last().unwrap()["result"];
    assert_eq!(result["parameters"][5]["name"], "min_id", "{result}");
    assert_eq!(result["parameters"][5]["read_by"], json!(["kept"]));
}

#[test]
fn mg_req_0698_parameters_listed_for_a_person() {
    let root = project("parameters-lines");
    // For a person, one line each; and never with a selection of models.
    let command = mergus_ports::ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: vec!["ls".to_owned(), "--parameters".to_owned()],
        current_dir: Some(root.clone()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = mergus_ports::Process::run(&mergus_ports::real::RealProcess, &command).unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    for line in [
        "run_date DATE: The date of the run's start time in UTC (mergus); read by dated\n",
        "countries VARCHAR[] = [\"PE\",\"BO\"] (code/project.toml); read by dated\n",
        "period_end TIMESTAMPTZ: End of that period, excluded (mergus); read by no model\n",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert_eq!(refused(&root, &["ls", "kept", "--parameters"]).0, "MG-1301");
}

#[test]
fn mg_req_0695_polars_steps_compute_with_the_parameters() {
    if !has_extensions() {
        return;
    }
    let root = project("parameters-polars");
    write(&root.join("code/models").join("lazy.py"), POLARS);
    if !with_polars(&root) {
        return;
    }
    assert!(computed(&succeeded(&root)).contains(&"lazy".to_owned()));
    let shown = result(&root, &["preview", "lazy"])["preview"].clone();
    assert_eq!(
        shown["untrusted_rows"],
        json!([[{"text": "8"}, {"text": "2026-04-01"}]])
    );
    assert_eq!(
        shown["parameters"],
        json!([
            {"name": "min_id", "value": "8", "origin": "code/project.toml"},
            {"name": "since", "value": "\"2026-04-01\"", "origin": "code/project.toml"},
        ])
    );
    let args = ["preview", "lazy", "--step", "big", "--param", "min_id=1"];
    let shown = result(&root, &args)["preview"].clone();
    assert_eq!(ids(&shown), ["7", "8"]);
    assert_eq!(
        shown["parameters"],
        json!([{"name": "min_id", "value": "1", "origin": "--param"}])
    );
    // MG-REQ-0696: `lazy` reads `since`; the SQL model that reads it is computed again too.
    change(&root, "since = 2026-04-01", "since = 2026-04-02");
    assert_eq!(computed(&succeeded(&root)), ["dated", "lazy"]);
}
