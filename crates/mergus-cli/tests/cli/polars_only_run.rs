//! MG-REQ-0687, MG-REQ-0689: every command that reads the project says that a `.py` model does
//! not return Polars data, or imports another package, and warns of a Python function applied to
//! rows, with the real binary and the real Python child.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::WrittenModel;
use serde_json::Value;

use crate::polars_run::polars_python;
use crate::support::{declare, mergus, new_project, write};

/// The commands that read the `.py` models of a project whose model `rates` is one of them.
const COMMANDS: [&[&str]; 5] = [
    &["validate"],
    &["plan"],
    &["run"],
    &["preview", "intermediate.rates"],
    &["backfill", "intermediate.rates", "--from", "2026-01-01"],
];

/// A step that returns SQL, and an import that is neither Polars nor of the standard library.
const REFUSED: &str = "import pandas\n\n\ndef rates(numbers):\n    return \"SELECT 1\"\n";

/// A step that applies a Python function to each value.
const APPLIED: &str = "import polars as pl\n\n\ndef rates(numbers):\n    \
     return numbers.select(pl.col(\"id\").map_elements(lambda x: x + 1, return_dtype=pl.Int64))\n";

/// The code, the severity and the line of each diagnostic of `events` on the model `rates`, by
/// code: each command reports them in its own order.
#[cfg(test)]
fn found(events: &[Value]) -> Vec<(String, String, i64)> {
    let mut found: Vec<_> = events
        .iter()
        .filter(|event| event["location"]["file"] == "code/models/rates.py")
        .map(|event| {
            let text = |key: &str| event[key].as_str().unwrap().to_owned();
            let line = event["location"]["line"].as_i64().unwrap();
            (text("code"), text("severity"), line)
        })
        .collect();
    found.sort();
    found
}

/// Whether `root` has an interpreter with `polars`, set in its configuration.
#[cfg(test)]
fn with_polars(root: &Path) -> bool {
    let Some(interpreter) = polars_python(root) else {
        return false;
    };
    let toml = root.join("code/project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    write(
        &toml,
        &format!("{text}\n[python]\ninterpreter = '{interpreter}'\n"),
    );
    true
}

#[test]
fn mg_req_0687_every_command_says_what_a_py_model_may_not_do() {
    let root = new_project("polars-only");
    let models = root.join("code/models");
    let (id, numbers) = (["id: int64"], ["intermediate.numbers"]);
    let rates = ("rates", REFUSED);
    declare(
        &root,
        &[
            WrittenModel::sql(numbers[0], &[], &id, "SELECT 1::BIGINT AS id"),
            WrittenModel::python("intermediate.rates", &numbers, &id, rates),
        ],
    );
    if !with_polars(&root) {
        return;
    }
    for command in COMMANDS {
        let args: Vec<&str> = command.iter().copied().chain(["--json"]).collect();
        let (events, code, stderr) = mergus(&root, &args);
        assert_eq!(code, Some(1), "{command:?} {events:?}\n{stderr}");
        let error = |code: &str, line| (code.to_owned(), "error".to_owned(), line);
        assert_eq!(
            found(&events),
            [error("MG-0644", 5), error("MG-0645", 1)],
            "{command:?}"
        );
    }

    write(&models.join("rates.py"), APPLIED);
    // A backfill needs an incremental model, which `rates` is not; it reads the project as `run`.
    for command in &COMMANDS[..4] {
        let args: Vec<&str> = command.iter().copied().chain(["--json"]).collect();
        let (events, code, stderr) = mergus(&root, &args);
        assert_eq!(code, Some(0), "{command:?} {events:?}\n{stderr}");
        let warned = [("MG-0646".to_owned(), "warning".to_owned(), 5)];
        assert_eq!(found(&events), warned, "{command:?}");
        if command == &["plan"] {
            // The warning does not stop the command: the plan is made.
            assert!(
                events.last().unwrap()["result"]["plan"].is_object(),
                "{events:?}"
            );
        }
    }
}
