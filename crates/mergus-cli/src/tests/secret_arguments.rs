//! MG-REQ-1002: a value of the command line that looks like a secret (MG-REQ-0363) is in no
//! event, log line, report, diagnostic or file.

use std::path::PathBuf;

use mergus_ports::FileSystem;

use super::{Outcome, PROJECT, ROOT, mergus, project};

/// The text in the place of a secret.
const PLACEHOLDER: &str = "<hidden>";

/// The password of every value below.
const PASSWORD: &str = "hunter2";

/// Every file of `files` whose name or bytes hold `text`.
fn holding(files: &dyn FileSystem, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = vec![PathBuf::from(ROOT)];
    for _ in 0..1_000 {
        let Some(path) = left.pop() else {
            return found;
        };
        if let Ok(entries) = files.list_dir(&path) {
            left.extend(entries);
            continue;
        }
        let bytes = files.read(&path).unwrap_or_default();
        if path.to_string_lossy().contains(text) || String::from_utf8_lossy(&bytes).contains(text) {
            found.push(path);
        }
    }
    panic!("more than 1000 files: {left:?}");
}

/// Runs `args` for a person, then with `--json`, and checks that neither shows the password.
fn never_shown(args: &[&str]) -> Outcome {
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ]);
    let mut json = args.to_vec();
    json.push("--json");
    let [_, last] = [args, &json].map(|args| {
        let outcome = mergus(&files, args);
        assert!(
            !format!("{outcome:?}").contains(PASSWORD),
            "{args:?}: {outcome:#?}"
        );
        assert_ne!(outcome.exit, 0, "{args:?} is not refused");
        assert_eq!(holding(&files, PASSWORD), Vec::<PathBuf>::new(), "{args:?}");
        outcome
    });
    last
}

/// The arguments of each command below that take a value of the command line, `{}`.
const COMMANDS: [&[&str]; 26] = [
    &["{}"],
    &["validate", "{}"],
    &["validate", "--{}"],
    &["validate", "--url={}"],
    &["run", "{}"],
    &["run", "+{}"],
    &["run", "{}+"],
    &["run", "--exclude", "{}"],
    &["run", "--env", "{}"],
    &["run", "--max-parallel={}"],
    &["run", "--max-wall-time", "{}"],
    &["backfill", "intermediate.orders", "--from", "{}"],
    &[
        "backfill",
        "intermediate.orders",
        "--from",
        "2026-01-01",
        "--to",
        "{}",
    ],
    &["plan", "{}"],
    &["ls", "{}"],
    &["lineage", "{}", "--upstream"],
    &["explain", "{}"],
    &["new", "model", "{}"],
    &["new", "model", "a", "--gold", "{}"],
    &["add", "source", "{}"],
    &["mv", "{}", "intermediate.shown"],
    &["mv", "intermediate.orders", "{}"],
    &["promote", "{}", "--to", "prod"],
    &["rollback", "{}", "--yes"],
    &["run", "status", "{}"],
    &["schema", "{}"],
];

#[test]
fn mg_req_1002_no_argument_shows_a_secret() {
    let url = format!("postgres://u:{PASSWORD}@h/db");
    let long = format!("a note with {url} in it");
    let key = ["-----BEGIN ", "PRIVATE KEY-----", PASSWORD].concat();
    for value in [&url, &long, &key] {
        for command in COMMANDS {
            let args: Vec<String> = command.iter().map(|it| it.replace("{}", value)).collect();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            never_shown(&args);
        }
    }
    for args in [
        ["--password", PASSWORD, "run"].as_slice(),
        &["run", "--api-key=hunter2"],
        &["run", "--db_password", "hunter2"],
        &["run", "db_password=hunter2"],
        &["run", "Api_Token='hunter2'"],
    ] {
        never_shown(args);
    }
}

/// What stands beside a secret stays.
#[test]
fn mg_req_1002_only_the_secret_is_hidden() {
    let url = "postgres://u:hunter2@h/db";
    let unknown = never_shown(&["ls", url]);
    let shown = &unknown.of("diagnostic")[0];
    assert_eq!(
        shown["message"],
        format!("`{PLACEHOLDER}` is not a selector: the methods are `tag:`, `source:` and `path:`")
    );
    let name = never_shown(&["new", "model", url]);
    let shown = &name.of("diagnostic")[0];
    assert_eq!(
        shown["message"],
        format!("model name `{PLACEHOLDER}` is not a lowercase identifier; use `{PLACEHOLDER}`")
    );
    assert_eq!(shown["hint"], format!("Use `{PLACEHOLDER}`."));
    // A longer word is not the secret, whatever part of it the secret is.
    for part in ["select", "elect", "lector"] {
        let url = format!("a://u:{part}@h");
        let longer = mergus(&project(&[("code/project.toml", PROJECT)]), &["ls", &url]);
        assert!(
            longer.stderr.contains("is not a selector:"),
            "{part}: {longer:?}"
        );
    }
    let started = never_shown(&["run", "--env", url]);
    assert_eq!(started.of("run_started")[0]["environment"], PLACEHOLDER);
}
