//! What a new user meets first, with the real binary: what `new` and `add source` create runs
//! (MG-REQ-1304), a `.py` model is kept like a SQL one, and the help. A test that needs the
//! DuckDB extensions or an interpreter with `polars` skips when it is missing and `CI` is unset;
//! in CI it fails instead.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{Process, ProcessCommand};
use serde_json::{Value, json};

use crate::polars_run::polars_python;
use crate::support::{has_extensions, mergus, new_project, run, texts, write};

/// A new project, its Python the interpreter that imports `polars`; `None` skips the test.
fn python_project(name: &str) -> Option<PathBuf> {
    let root = new_project(name);
    let python = polars_python(&root)?;
    let file = root.join("project.toml");
    let text = String::from_utf8(RealFileSystem.read(&file).unwrap()).unwrap();
    write(
        &file,
        &format!("{text}\n[python]\ninterpreter = '{python}'\n"),
    );
    Some(root)
}

/// `mergus <args>` in `root`, which must succeed.
fn succeeds(root: &Path, args: &[&str]) -> Vec<Value> {
    let (events, code, stderr) = mergus(root, args);
    assert_eq!(code, Some(0), "{args:?}: {events:?}\n{stderr}");
    events
}

/// The preview of the model `name` of `root`.
fn preview(root: &Path, name: &str) -> Value {
    let events = succeeds(root, &["preview", name, "--json"]);
    events.last().unwrap()["result"]["preview"].clone()
}

#[test]
fn mg_req_1304_what_new_and_add_source_create_is_valid_and_runs() {
    let Some(root) = python_project("scaffolded") else {
        return;
    };
    for args in [
        &["new", "model", "orders", "--json"][..],
        &["new", "model", "refunds", "--sql", "--json"],
        &["new", "model", "events", "--py", "--json"],
        &["new", "model", "customers", "--gold", "sales", "--json"],
        &[
            "new", "model", "visits", "--py", "--gold", "sales", "--json",
        ],
    ] {
        succeeds(&root, args);
        succeeds(&root, &["validate", "--json"]);
    }
    for name in ["orders", "refunds", "events", "customers", "visits"] {
        let rows = texts(&preview(&root, name));
        assert_eq!(rows, [[Some("1".to_owned())]], "{name}");
    }
    if has_extensions() {
        // One after the other: `orders` and `refunds` are the same query.
        for name in ["orders", "refunds", "events"] {
            succeeds(&root, &["run", name, "--json"]);
        }
    }
    succeeds(&root, &["add", "source", "crm", "--json"]);
    succeeds(&root, &["validate", "--json"]);
}

/// A `.py` model that gives instants in the zone of Lima, two texts, a time, a category and a
/// column with no value, and as many rows as `{rows}`.
const VISITS: &str = r#"from datetime import datetime, time

import polars as pl


def visits():
    return pl.LazyFrame(
        {"at": [datetime(2026, 1, 1)], "who": ["ana"], "hour": [time(1, 2, 3)], "none": [None]}
    ).with_columns(
        pl.col("at").dt.replace_time_zone("UTC").dt.convert_time_zone("America/Lima"),
        pl.col("who").cast(pl.Categorical).alias("kind"),
    ).head({rows})
"#;

/// A reader of [`VISITS`] in Polars, which says the zone it sees.
const ZONED: &str = r#"import polars as pl


def zoned(visits):
    return visits.select(
        pl.col("at").dt.to_string("%H:%M %Z").alias("shown"), "at", "who", "hour", "none"
    )
"#;

/// MG-REQ-0526, MG-REQ-0604: a `.py` model with `materialize = true` is stored, with a zone
/// other than UTC and with no rows, and a run that reads what was stored gives what the first
/// gave.
// size: one project, whose model gives a row then none, each stored, then read
#[test]
fn mg_req_0526_a_python_model_of_any_zone_or_without_rows_is_stored() {
    if !has_extensions() {
        return;
    }
    let Some(root) = python_project("stored-python") else {
        return;
    };
    let models = root.join("models");
    write(
        &models.join("mergus.toml"),
        "[visits]\nmaterialize = true\n",
    );
    for rows in ["1", "0"] {
        write(&models.join("visits.py"), &VISITS.replace("{rows}", rows));
        write(&models.join("zoned.py"), ZONED);
        write(
            &models.join("counted.sql"),
            "SELECT count(*) AS n FROM visits",
        );
        let (events, code, stderr) = run(&root, &["visits+"]);
        // A `.sql` model cannot read a `.py` one yet.
        assert_eq!(code, Some(10), "{events:?}\n{stderr}");
        RealFileSystem
            .remove_file(&models.join("counted.sql"))
            .unwrap();
        succeeds(&root, &["run", "--json"]);
        let first = preview(&root, "zoned");
        // Only the stored table is left of `visits`.
        let work = root.join(".mergus").join("work");
        for kept in ["candidates", "previews"] {
            if RealFileSystem.exists(&work.join(kept)).unwrap() {
                RealFileSystem.remove_dir_all(&work.join(kept)).unwrap();
            }
        }
        write(
            &models.join("zoned.py"),
            &ZONED.replace("(visits)", "(visits)  "),
        );
        let events = succeeds(&root, &["run", "--json"]);
        let computed = events
            .iter()
            .filter(|event| event["type"] == "step_finished");
        let computed: Vec<&Value> = computed.map(|event| &event["model"]).collect();
        assert_eq!(computed, [&json!("zoned")]);
        let again = preview(&root, "zoned");
        assert_eq!(again["untrusted_rows"], first["untrusted_rows"]);
        assert_eq!(again["columns"], first["columns"]);
        if rows == "1" {
            let row = texts(&again).remove(0);
            assert_eq!(row[0].as_deref(), Some("19:00 -05"));
            assert_eq!(row[1].as_deref(), Some("2026-01-01 00:00:00+00"));
        }
    }
}

/// The exit code and the standard output of `mergus <args>` in a folder without a project.
fn printed(args: &[&str]) -> (Option<i32>, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(PathBuf::from(env!("CARGO_TARGET_TMPDIR"))),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    (output.code, String::from_utf8(output.stdout).unwrap())
}

/// MG-REQ-1356: the help is the table of the commands, for the binary and for one command.
#[test]
fn mg_req_1356_help_lists_commands_and_options() {
    let (code, text) = printed(&["--help"]);
    assert_eq!(code, Some(0));
    for command in ["run", "new model", "add source", "python install"] {
        let line = format!("\n  {command:<15}  ");
        assert!(text.contains(&line), "{command}: {text}");
    }
    for args in [&["run", "--help"][..], &["run", "-h"], &["--help", "run"]] {
        let (code, text) = printed(args);
        assert_eq!(code, Some(0), "{args:?}");
        assert!(text.starts_with("Usage: mergus run "), "{text}");
        for option in [
            "--env <value>",
            "--max-parallel <number>",
            "--exclude <selection>",
        ] {
            assert!(text.contains(&format!("\n  {option}")), "{option}: {text}");
        }
        assert!(text.contains("Default: `prod`."), "{text}");
    }
}
