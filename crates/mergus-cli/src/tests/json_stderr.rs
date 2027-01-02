//! MG-REQ-1128: with `--json`, standard error holds only log lines.

use mergus_ports::{FileSystem, Keychain};
use mergus_sim::{SimKeychain, SimRandom};
use serde_json::{Value, json};

use super::ops::{FileOps, run_full};
use super::ops_failures::Failing;
use super::{
    Outcome, PROJECT, ROOT, Setup, extended, mergus, mergus_in, project, shop, storing, work,
};
use mergus_runtime::{Answer, Asked, CancelToken, Person};

/// The lines of standard error, each checked to be one log line of MG-REQ-1103.1.
fn log_lines(outcome: &Outcome) -> Vec<Value> {
    let lines: Vec<Value> = outcome
        .stderr
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("{line:?}")))
        .collect();
    for line in &lines {
        let keys: Vec<&str> = line
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            ["event", "fields", "level", "message", "run_id", "timestamp"]
        );
        assert_eq!(line["message"], line["event"], "{line}");
        let levels = ["error", "warn", "info", "debug"];
        assert!(levels.contains(&line["level"].as_str().unwrap()), "{line}");
        assert!(line["fields"].is_object(), "{line}");
    }
    lines
}

#[test]
fn mg_req_1128_json_stderr_holds_only_log_lines() {
    let ops = FileOps::new();
    let files = storing(project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", "SELECT 1 AS id"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ninputs: {stg_orders: intermediate.stg_orders}\n\
             code: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT id FROM stg_orders"),
    ]));
    // What Mergus itself does fails in the step's session: exit code 10 (MG-REQ-0153.3).
    let engine = extended();
    let database = Failing(Box::new(engine), "result ");
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(outcome.exit, 10, "{outcome:?}");
    let run_id = outcome.events()[0]["run_id"].as_str().unwrap().to_owned();
    let lines = log_lines(&outcome);
    assert!(lines.iter().all(|line| line["run_id"] == run_id.as_str()));
    // MG-REQ-1128.1: each line of the log file, as the same object on one line.
    let log = work(&format!("logs/{run_id}.jsonl"));
    let log = String::from_utf8(files.read(&log).unwrap()).unwrap();
    assert!(!log.is_empty());
    let (last, logged) = lines.split_last().unwrap();
    let written: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(logged, written);
    assert!(outcome.stderr.starts_with(&log), "{outcome:?}");
    // MG-REQ-1128.3: one line for the internal error, the last one.
    assert_eq!(last["level"], "error");
    assert_eq!(last["message"], "internal_error");
}

/// MG-REQ-1128.2: a warning printed for a person beside a document is a log line.
#[test]
fn mg_req_1128_warning_beside_a_document_is_a_log_line() {
    let files = storing(project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/stg_forecast.model.yaml",
            "pauta: 1\nname: intermediate.stg_forecast\n\
             code: {python: {file: stg_forecast.py, function: stg_forecast}}\n\
             columns: {id: int64}\n",
        ),
        (
            "code/models/stg_forecast.py",
            "def stg_forecast():\n    return None\n",
        ),
        (
            "code/models/gold/sales/forecast.model.yaml",
            "pauta: 1\nname: gold.sales.forecast\n\
             inputs: {stg_forecast: intermediate.stg_forecast}\ncode: {duckdb: forecast.sql}\n\
             columns: {id: int64}\n",
        ),
        (
            "code/models/gold/sales/forecast.sql",
            "SELECT * FROM stg_forecast",
        ),
        (
            "code/models/gold/sales/mergus.toml",
            "[forecast]\nfresh = \"1 day\"\n",
        ),
    ]));
    let outcome = mergus(&files, &["schedule", "status", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let lines = log_lines(&outcome);
    assert_eq!(lines.len(), 1, "{outcome:?}");
    assert_eq!(lines[0]["level"], "warn");
    assert_eq!(lines[0]["message"], "diagnostic");
    assert_eq!(lines[0]["fields"], json!({"code": "MG-0719"}));
    // MG-REQ-1128.5: without `--json` it is for a person.
    let human = mergus(&files, &["schedule", "status"]);
    assert!(human.stderr.starts_with("warning"), "{human:?}");
}

/// MG-REQ-1128.4: no result, usage or help text on standard error.
#[test]
fn mg_req_1128_no_text_for_a_person() {
    let files = shop();
    for args in [
        &["ls", "--json"][..],
        &["doctor", "--json"],
        &["explain", "MG-0302", "--json"],
        &["validate", "--json", "--verbose"],
        &["frobnicate", "--json"],
        &["new", "model", "m", "--dry-run", "--json"],
    ] {
        let outcome = mergus(&files, args);
        assert_eq!(outcome.stderr, "", "{args:?}: {outcome:?}");
        outcome.events();
    }
    // `init` asks nothing: the defaults answer.
    let empty = project(&[]);
    let typed = Some("other\n\n\n");
    let outcome = mergus_in(&empty, ROOT, &["init", "--json"], typed);
    assert_eq!(
        (outcome.exit, outcome.stderr.as_str()),
        (0, ""),
        "{outcome:?}"
    );
    let project = super::text(&empty, "code/project.toml").unwrap();
    assert!(project.contains("name = \"sales\""), "{project}");
}

/// A terminal where the user types one hidden line.
struct Terminal;

impl Person for Terminal {
    fn can_answer(&self, asked: Asked) -> bool {
        asked == Asked::Secret
    }

    fn answer(&self, _: Asked, _: &CancelToken) -> Answer {
        Answer::Text("hunter2".to_owned())
    }
}

/// MG-REQ-1007.2: the prompt is written once, and not at all with `--json`.
#[test]
fn mg_req_1007_no_prompt_with_json() {
    for (args, prompt) in [
        (&["secret", "set", "crm"][..], "Value of secret crm: "),
        (&["secret", "set", "crm", "--json"], ""),
    ] {
        let files = project(&[]);
        let random = SimRandom::new(7);
        let keychain = SimKeychain::new();
        let outcome = Setup {
            files: &files,
            cwd: ROOT,
            args,
            vars: &[],
            random: &random,
            seed: 7,
            terminal: false,
            input: None,
        }
        .run_on(&keychain, &Terminal);
        assert_eq!((outcome.exit, outcome.stderr.as_str()), (0, prompt));
        let stored = keychain.get("mergus", "crm").unwrap();
        assert_eq!(stored.as_deref(), Some("hunter2"));
    }
}
