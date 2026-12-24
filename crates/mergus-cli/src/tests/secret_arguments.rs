//! MG-REQ-1002: a value of the command line that looks like a secret (MG-REQ-0363) is in no
//! event, log line, report, diagnostic or file.

use std::path::PathBuf;

use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimRandom};

use super::{Outcome, PROJECT, ROOT, START, mergus, project};
use crate::error::CliError;
use crate::mode::Mode;
use crate::output::Output;
use crate::output::hidden::PLACEHOLDER;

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
        ("project.toml", PROJECT),
        ("models/orders.sql", "SELECT 1 AS id\n"),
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
const COMMANDS: [&[&str]; 24] = [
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
    &["backfill", "orders", "--from", "{}"],
    &["backfill", "orders", "--from", "2026-01-01", "--to", "{}"],
    &["plan", "{}"],
    &["ls", "{}"],
    &["lineage", "{}", "--upstream"],
    &["explain", "{}"],
    &["new", "model", "{}"],
    &["new", "model", "a", "--gold", "{}"],
    &["add", "source", "{}"],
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
        let longer = mergus(&project(&[("project.toml", PROJECT)]), &["ls", &url]);
        assert!(
            longer.stderr.contains("is not a selector:"),
            "{part}: {longer:?}"
        );
    }
    let started = never_shown(&["run", "--env", url]);
    assert_eq!(started.of("run_started")[0]["environment"], PLACEHOLDER);
}

/// Every way to write a parameter whose value is a secret.
#[test]
fn mg_req_1002_an_event_hides_the_secret_of_a_parameter() {
    for (given, hidden) in [
        ("country=\"postgres://u:hunter2@h/db\"", "country="),
        ("country='postgres://u:hunter2@h/db'", "country="),
        ("country=postgres://u:hunter2@h/db", "country="),
        (
            "country=[\"PE\", \"postgres://u:hunter2@h/db\"]",
            "country=",
        ),
        ("country=\"postgres:\\u002F/u:hunter2@h/db\"", "country="),
        ("db_password=\"hunter2\"", "db_password="),
        ("DB_PASSWORD=hunter2", "DB_PASSWORD="),
        ("api_token=[\"a\", \"hunter2\"]", "api_token="),
        ("country=\"a=postgres://u:hunter2@h/db\"", "country="),
    ] {
        let hidden = format!("{hidden}{PLACEHOLDER}");
        let outcome = never_shown(&["preview", "orders", "--param", given]);
        let started = &outcome.of("run_started")[0]["arguments"];
        let expected = ["preview", "orders", "--param", &hidden, "--json"];
        assert_eq!(*started, serde_json::json!(expected), "{given}");
        let inline = format!("--param={given}");
        let outcome = never_shown(&["preview", "orders", &inline]);
        let started = &outcome.of("run_started")[0]["arguments"];
        let inline = format!("--param={hidden}");
        assert_eq!(started[2], inline, "{given}");
    }
}

/// What does not look like a secret is written as it was given.
#[test]
fn mg_req_1002_an_event_keeps_every_other_argument() {
    let files = project(&[("project.toml", PROJECT)]);
    for given in [
        "country=\"PE\"",
        "url=\"https://example.com/a?b=c@d\"",
        "url=\"ssh://git@example.com:22/a\"",
        "password_age=3",
        "key=\"secret:erp\"",
        "erp_token=\"secret:erp\"",
        "at=2026-01-01T00:00:00Z",
    ] {
        let args = ["preview", "orders", "--param", given, "--json"];
        let outcome = mergus(&files, &args);
        let started = &outcome.of("run_started")[0]["arguments"];
        assert_eq!(*started, serde_json::json!(args));
    }
    // A word that is no option names no value.
    let args = ["run", "erp_token", "orders", "--json"];
    let started = &mergus(&files, &args).of("run_started")[0]["arguments"];
    assert_eq!(*started, serde_json::json!(args));
}

/// An error that no event can carry is hidden too.
#[test]
fn mg_req_1002_an_internal_error_shows_no_secret() {
    let files = project(&[]);
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut output = Output::new(
        Mode::Plain,
        false,
        (&clock, &files),
        &SimRandom::new(7),
        &mut stdout,
        &mut stderr,
    );
    output.hide(&["a://u:hunter2@h".to_owned()]);
    output.internal(&CliError::Internal("no a://u:hunter2@h".to_owned()));
    drop(output);
    let shown = String::from_utf8(stderr).unwrap();
    let expected = format!("error[MG-1304]: internal error: no {PLACEHOLDER}\n");
    assert!(shown.starts_with(&expected), "{shown}");
}
