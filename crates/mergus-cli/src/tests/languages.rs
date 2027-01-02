//! MG-REQ-1319 and MG-REQ-1320: which language a person reads, and that it changes nothing else.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, quote_identifier, sql};
use mergus_runtime::{Language, language};
use mergus_sim::{SimEnvironment, SimFileSystem, SimRandom};
use serde_json::Value;

use super::ops::{FileOps, run_full};
use super::{Outcome, PROJECT, ROOT, Setup, broken, extended, project, storing};

/// Runs `mergus <args>` on a project with two problems, with the variables `vars`.
fn with_variables(args: &[&str], vars: &[(&str, &str)]) -> Outcome {
    let random = SimRandom::new(7);
    let files = broken();
    let setup = Setup {
        files: &files,
        cwd: ROOT,
        args,
        vars,
        random: &random,
        seed: 7,
        input: None,
        terminal: false,
    };
    setup.run()
}

/// The language `outcome` of `validate` says the problems of the project in.
fn spoken(outcome: &Outcome) -> Language {
    let spanish = outcome.stderr.contains("clave desconocida");
    let english = outcome.stderr.contains("unknown key");
    assert_ne!(spanish, english, "{outcome:?}");
    if spanish {
        Language::Spanish
    } else {
        Language::English
    }
}

/// The words of a command, the variables it is run with and the language it speaks.
type Case = (
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
    Language,
);

#[test]
fn mg_req_1319_language_chosen_by_option_variable_and_system() {
    use Language::{English, Spanish};
    // MG-REQ-1319.1: the option, then `MERGUS_LANG`, then the first variable of the system that
    // is set and not empty.
    const ALL_ENGLISH: &[(&str, &str)] = &[("MERGUS_LANG", "en"), ("LC_ALL", "en_US.UTF-8")];
    let cases: [Case; 14] = [
        (&["validate"], &[], English),
        (&["validate", "--lang", "es"], ALL_ENGLISH, Spanish),
        (&["validate", "--lang=es"], ALL_ENGLISH, Spanish),
        (&["validate", "--lang", "en"], &[("LANG", "es")], English),
        // The option wins over a variable that names no language too.
        (
            &["validate", "--lang", "es"],
            &[("MERGUS_LANG", "fr")],
            Spanish,
        ),
        (
            &["validate"],
            &[("MERGUS_LANG", "es"), ("LC_ALL", "en")],
            Spanish,
        ),
        (
            &["validate"],
            &[("MERGUS_LANG", ""), ("LC_ALL", "es")],
            Spanish,
        ),
        (
            &["validate"],
            &[("LC_ALL", "C"), ("LC_MESSAGES", "es"), ("LANG", "es")],
            English,
        ),
        (
            &["validate"],
            &[("LC_ALL", ""), ("LC_MESSAGES", "es_PE"), ("LANG", "en")],
            Spanish,
        ),
        (&["validate"], &[("LANG", "es_ES.UTF-8")], Spanish),
        (&["validate"], &[("LANG", "es-MX")], Spanish),
        (&["validate"], &[("LANG", "es.UTF-8")], Spanish),
        (&["validate"], &[("LANG", "es@euro")], Spanish),
        (&["validate"], &[("LANG", "est_EE")], English),
    ];
    for (args, vars, expected) in cases {
        let outcome = with_variables(args, vars);
        assert_eq!(spoken(&outcome), expected, "{args:?} {vars:?}");
    }
    displayed();
    invalid();
}

/// The language the system displays counts when no variable says one, as on Windows.
fn displayed() {
    let spoken = |vars: &[(&str, &str)], displayed: &str| {
        let environment = SimEnvironment::new(vars.iter().copied(), None);
        language(&[], &environment.with_display_language(displayed))
    };
    assert_eq!(spoken(&[], "es-PE"), Language::Spanish);
    assert_eq!(spoken(&[], "fr-FR"), Language::English);
    assert_eq!(spoken(&[("LANG", "en_US")], "es-PE"), Language::English);
}

/// Any other value is an invalid command line, but a variable never breaks `--json`.
fn invalid() {
    let bad: [&[(&str, &str)]; 2] = [&[], &[("MERGUS_LANG", "ES")]];
    let option = with_variables(&["validate", "--lang", "fr"], bad[0]);
    let variable = with_variables(&["validate"], bad[1]);
    for (outcome, name) in [(&option, "--lang"), (&variable, "MERGUS_LANG")] {
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        assert!(outcome.stderr.starts_with("error[MG-1301]"), "{outcome:?}");
        assert!(outcome.stderr.contains(name), "{outcome:?}");
    }
    let json = with_variables(&["validate", "--json"], bad[1]);
    let plain = with_variables(&["validate", "--json"], &[]);
    assert_eq!((&json.stdout, json.exit), (&plain.stdout, plain.exit));
    let warning: Value = serde_json::from_str(json.stderr.lines().next().unwrap()).unwrap();
    assert_eq!(warning["level"], "warn", "{json:?}");
    assert_eq!(warning["fields"]["code"], "MG-1301", "{json:?}");
}

/// What a command leaves: what it prints, every file of the project and every row of `ops`.
struct Left {
    outcome: Outcome,
    files: BTreeMap<PathBuf, Vec<u8>>,
    rows: Vec<String>,
}

impl Left {
    /// What `mergus <args>` leaves on a project whose run warns and then fails.
    fn by(args: &[&str]) -> Self {
        let files = failing();
        let ops = FileOps::new();
        let database = extended();
        let outcome = run_full(&files, args, (&ops, &database), 7);
        let mut found = BTreeMap::new();
        read(&files, Path::new(ROOT), &mut found);
        let mut rows = Vec::new();
        if RealFileSystem.exists(&ops.file).unwrap() {
            let tables = sql!("SELECT table_name FROM information_schema.tables ORDER BY 1");
            for table in ops.strings(&tables) {
                let table = quote_identifier(&table);
                let every = sql!(
                    "SELECT CAST(t AS VARCHAR) FROM {table} AS t ORDER BY 1",
                    table
                );
                rows.extend(ops.strings(&every));
            }
        }
        Self {
            outcome,
            files: found,
            rows,
        }
    }

    /// Checks that all but the text for a person is that of `other`.
    fn assert_same(&self, other: &Self) {
        assert_eq!(self.outcome.exit, other.outcome.exit);
        let names = |left: &Self| left.files.keys().cloned().collect::<Vec<_>>();
        assert_eq!(names(self), names(other));
        for (path, bytes) in &self.files {
            // It names the store of its own.
            if path.ends_with("code/project.toml") {
                continue;
            }
            let same = other.files.get(path) == Some(bytes);
            assert!(
                same,
                "{}: {}",
                path.display(),
                String::from_utf8_lossy(bytes)
            );
        }
        assert_eq!(self.rows, other.rows);
    }
}

/// A project with a test that warns and a model that DuckDB refuses while it runs, and
/// another project in it that is not valid.
fn failing() -> SimFileSystem {
    storing(project(&[
        ("code/project.toml", PROJECT),
        ("other/code/project.toml", "name = \"sales\"\nnone = 1\n"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id"),
        (
            "code/models/totals.model.yaml",
            "pauta: 1\nname: intermediate.totals\ninputs: {orders: intermediate.orders}\n\
             code: {duckdb: totals.sql}\ncolumns: {id: int32}\n",
        ),
        (
            "code/models/totals.sql",
            "SELECT CAST(error('no totals') AS INTEGER) AS id FROM orders",
        ),
    ]))
}

/// Adds to `found` every file under `dir` of `files`.
fn read(files: &SimFileSystem, dir: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for path in files.list_dir(dir).unwrap() {
        match files.read(&path) {
            Ok(bytes) => {
                found.insert(path, bytes);
            }
            Err(_) => read(files, &path, found),
        }
    }
}

/// `value` without the members `message` and `hint`, at any depth.
fn without_text(value: &mut Value) {
    match value {
        Value::Object(members) => {
            members.retain(|name, _| name != "message" && name != "hint");
            members.values_mut().for_each(without_text);
        }
        Value::Array(items) => items.iter_mut().for_each(without_text),
        _ => {}
    }
}

/// The documents and events `outcome` printed, without their text.
fn data(outcome: &Outcome) -> Vec<Value> {
    let mut events = outcome.events();
    events.iter_mut().for_each(without_text);
    events
}

#[test]
fn mg_req_1320_language_changes_only_human_text() {
    let commands: [&[&str]; 6] = [
        &["run"],
        // `plan` says in words that `orders` is computed too.
        &["plan", "intermediate.totals"],
        &["validate", "--project", "other"],
        &["ls"],
        &["explain", "MG-0304"],
        &["explain", "intermediate.orders"],
    ];
    for command in commands {
        let [english, spanish] = ["en", "es"].map(|language| {
            let with = |options: &[&str]| Left::by(&[command, options].concat());
            (
                with(&["--lang", language]),
                with(&["--lang", language, "--json"]),
            )
        });
        // What a person reads is in their language; every file and every row is the same.
        assert_ne!(english.0.outcome, spanish.0.outcome, "{command:?}");
        english.0.assert_same(&spanish.0);
        english.1.assert_same(&spanish.1);
        assert_eq!(
            data(&english.1.outcome),
            data(&spanish.1.outcome),
            "{command:?}"
        );
        // The log of a program is stored text: English.
        assert_eq!(
            english.1.outcome.stderr, spanish.1.outcome.stderr,
            "{command:?}"
        );
    }
    ran();
    asked_with_json();
}

/// The run compared failed and left its journal in the rows of `ops`.
fn ran() {
    let left = Left::by(&["run", "--json", "--lang", "es"]);
    let codes: Vec<Value> = left.outcome.of("diagnostic");
    let codes: Vec<&str> = codes.iter().filter_map(|it| it["code"].as_str()).collect();
    assert_eq!(codes, ["MG-0708"]);
    assert_ne!(left.outcome.exit, 0);
    assert!(left.rows.len() > 5, "{:?}", left.rows);
}

/// MG-REQ-1320.1: with `--json`, the text is English unless `--lang` asks for another language.
fn asked_with_json() {
    let plain = with_variables(&["validate", "--json"], &[]);
    let system = with_variables(
        &["validate", "--json"],
        &[("LANG", "es"), ("MERGUS_LANG", "es")],
    );
    assert_eq!(plain, system);
    let asked = with_variables(&["validate", "--json", "--lang", "es"], &[]);
    let texts = |outcome: &Outcome| -> Vec<(String, String)> {
        let of = |event: &Value, name: &str| event[name].as_str().unwrap().to_owned();
        let found = outcome.of("diagnostic").into_iter();
        found
            .map(|event| (of(&event, "message"), of(&event, "hint")))
            .collect()
    };
    let (english, spanish) = (texts(&plain), texts(&asked));
    assert_eq!(english.len(), 2, "{plain:?}");
    for (before, after) in english.iter().zip(&spanish) {
        assert_ne!(before.0, after.0);
        assert_ne!(before.1, after.1);
    }
    assert_eq!(data(&plain), data(&asked));
}
