//! MG-REQ-0699: `mergus fmt` writes the `.sql` models in the form of MG-REQ-0677.

use serde_json::{Value, json};

use super::{Outcome, PROJECT, mergus, project, text};

/// A model that is not in its form, and the form.
const WRITTEN: &str = "with sales as (select 1 as id) -- all\nselect * from sales;";
const FORM: &str = "WITH sales AS (\n    select 1 as id\n)\n-- all\nselect * from sales\n";

/// The files that are not `.sql` models, or already have their form.
const OTHERS: [(&str, &str); 5] = [
    ("code/project.toml", PROJECT),
    (
        "code/models/done.model.yaml",
        "pauta: 1\nname: intermediate.done\ncode: {duckdb: done.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/done.sql", "SELECT 1 AS id\n"),
    (
        "code/models/days.model.yaml",
        "pauta: 1\nname: intermediate.days\ncode: {python: {file: days.py, function: days}}\n\
         columns: {id: int32}\n",
    ),
    ("code/models/days.py", "def days( ):\n  return 'SELECT 1'\n"),
];

fn files(models: &[(&str, &str)]) -> mergus_sim::SimFileSystem {
    project(&[&OTHERS[..], models].concat())
}

/// The codes of the errors of `outcome`.
fn codes(outcome: &Outcome) -> Vec<Value> {
    let diagnostics = outcome.of("diagnostic");
    diagnostics
        .iter()
        .filter(|event| event["severity"] == "error")
        .map(|event| event["code"].clone())
        .collect()
}

// size: one project: each file before, and as `fmt` leaves it
#[test]
fn mg_req_0699_fmt_writes_the_canonical_form() {
    let models = [
        (
            "code/models/b.model.yaml",
            "pauta: 1\nname: intermediate.b\ncode: {duckdb: b.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/b.sql", WRITTEN),
        (
            "code/models/a/c.model.yaml",
            "pauta: 1\nname: intermediate.c\ncode: {duckdb: c.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/a/c.sql", "SELECT 1 AS id\r\n"),
    ];
    let files = files(&models);
    let unchanged = || {
        for (path, before) in OTHERS {
            assert_eq!(text(&files, path).unwrap(), before, "{path}");
        }
    };
    // MG-REQ-0699.3: `--dry-run` and `--check` list the files and write none.
    let list = "code/models/a/c.sql\ncode/models/b.sql\n";
    for (option, exit) in [("--dry-run", 0), ("--check", 1)] {
        let outcome = mergus(&files, &["fmt", option]);
        assert_eq!(
            (outcome.exit, outcome.stdout.as_str()),
            (exit, list),
            "{outcome:?}"
        );
        assert_eq!(outcome.stderr, "", "{option}");
        let json = mergus(&files, &["fmt", option, "--json"]);
        assert_eq!(json.exit, exit, "{json:?}");
        assert_eq!(
            json.events(),
            [json!({"changed": ["code/models/a/c.sql", "code/models/b.sql"]})]
        );
        assert_eq!(text(&files, "code/models/b.sql").unwrap(), WRITTEN);
    }
    let both = mergus(&files, &["fmt", "--check", "--dry-run"]);
    assert_eq!(both.exit, 1, "{both:?}");
    assert!(both.stderr.starts_with("error[MG-1301]"), "{both:?}");
    // MG-REQ-0699.2: it writes the files that change, and only them.
    let done = mergus(&files, &["fmt"]);
    assert_eq!(
        (done.exit, done.stdout.as_str(), done.stderr.as_str()),
        (0, list, "")
    );
    assert_eq!(text(&files, "code/models/b.sql").unwrap(), FORM);
    assert_eq!(
        text(&files, "code/models/a/c.sql").unwrap(),
        "SELECT 1 AS id\n"
    );
    unchanged();
    // Run again, it changes nothing.
    for option in ["--quiet", "--dry-run", "--check"] {
        let again = mergus(&files, &["fmt", option]);
        assert_eq!((again.exit, again.stdout.as_str()), (0, ""), "{again:?}");
    }
    let again = mergus(&files, &["fmt", "--json"]);
    assert_eq!(again.events(), [json!({"changed": []})]);
}

#[test]
fn mg_req_0699_1_models_with_errors_are_not_written() {
    let models = [
        (
            "code/models/b.model.yaml",
            "pauta: 1\nname: intermediate.b\ncode: {duckdb: b.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/b.sql", WRITTEN),
        (
            "code/models/wrong.model.yaml",
            "pauta: 1\nname: intermediate.wrong\ncode: {duckdb: wrong.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/wrong.sql", "SELECT * FROM nothing"),
        (
            "code/models/worse.model.yaml",
            "pauta: 1\nname: intermediate.worse\ncode: {duckdb: worse.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/worse.sql", "CREATE TABLE a (id INTEGER)"),
    ];
    let files = files(&models);
    for option in ["--json", "--check", "--dry-run"] {
        let outcome = mergus(
            &files,
            &["fmt", option, "--json"][..if option == "--json" { 2 } else { 3 }],
        );
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        assert_eq!(codes(&outcome), ["MG-0661", "MG-0661"], "{outcome:?}");
    }
    let validated = mergus(&files, &["validate", "--json"]);
    assert_eq!(codes(&validated), ["MG-0661", "MG-0661"]);
    for (path, before) in models {
        assert_eq!(text(&files, path).unwrap(), before, "{path}");
    }
}
