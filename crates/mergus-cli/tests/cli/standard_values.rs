//! MG-REQ-0384 through the real binary: the values of a project in standard syntax, and the
//! errors of any other form.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};
use serde_json::Value;

use crate::support::{declare, new_project, work_of, write};
use mergus_sim::WrittenModel;

/// What `mergus <args>` printed in `root`, one JSON value per line, and its exit code.
#[cfg(test)]
pub fn mergus(root: &Path, args: &[&str]) -> (Vec<Value>, Option<i32>) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let events = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    (events.collect(), output.code)
}

/// The code, the file, the line and the message of each diagnostic of `events`.
#[cfg(test)]
pub fn found(events: &[Value]) -> Vec<(String, String, u64, String)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut found: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic")
        .map(|event| {
            (
                text(&event["code"]),
                text(&event["location"]["file"]),
                event["location"]["line"].as_u64().unwrap_or(0),
                text(&event["message"]),
            )
        })
        .collect();
    found.sort();
    found
}

/// The code and the line of each diagnostic of `mergus validate --json` in `root`, and its
/// exit code.
#[cfg(test)]
pub fn validated(root: &Path) -> (Vec<(String, u64)>, Option<i32>) {
    let (events, code) = mergus(root, &["validate", "--json"]);
    let places = found(&events).into_iter();
    (
        places.map(|(code, _, line, _)| (code, line)).collect(),
        code,
    )
}

#[cfg(test)]
pub fn read(path: &Path) -> String {
    String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap()
}

/// The fingerprints of the plan `mergus plan` writes in `root`, which it then removes.
#[cfg(test)]
pub fn fingerprints(root: &Path) -> Vec<Value> {
    let (events, code) = mergus(root, &["plan", "--json"]);
    assert_eq!(code, Some(0), "{events:?}");
    let plans = RealFileSystem
        .list_dir(&work_of(root).join("plans"))
        .unwrap();
    assert_eq!(plans.len(), 1, "{plans:?}");
    let plan: Value = serde_json::from_str(&read(&plans[0])).unwrap();
    RealFileSystem.remove_file(&plans[0]).unwrap();
    let steps = plan["steps"].as_array().unwrap().iter();
    let found: Vec<Value> = steps.map(|step| step["fingerprint"].clone()).collect();
    assert!(
        !found.is_empty() && found.iter().all(Value::is_string),
        "{plan}"
    );
    found
}

/// The folder file of the models of `root`.
#[cfg(test)]
pub fn folder(root: &Path) -> PathBuf {
    root.join("code/models").join("mergus.toml")
}

/// A project with the model `orders`, a source and `text` in its folder file.
#[cfg(test)]
pub fn project(name: &str, text: &str) -> PathBuf {
    let root = new_project(name);
    let columns = ["id: int32", "amount: int32"];
    let orders = "SELECT 1 AS id, 1 AS amount";
    declare(
        &root,
        &[WrittenModel::sql(
            "intermediate.orders",
            &[],
            &columns,
            orders,
        )],
    );
    write(&folder(&root), text);
    root
}

/// A source with each value of MG-REQ-0384 in its form.
const SOURCE: &str = "kind = \"database\"\nengine = \"duckdb\"\n\
                      location = \"shop.duckdb\"\n\
                      window = { start = 22:00:00, end = 06:00:00 }\n[tables.lines]\n\
                      key = \"id\"\nincremental = \"at\"\noverlap = \"90 minutes\"\n\
                      deletes = { column = \"gone\" }\n";

/// Each value of [`SOURCE`], its line, a value of a former version and the form the error shows.
const FORMER: [(&str, u64, &str, &str); 3] = [
    (
        "{ start = 22:00:00, end = 06:00:00 }",
        4,
        "\"22:00-06:00\"",
        "{ start = 22:00:00, end = 06:00:00 }",
    ),
    ("\"90 minutes\"", 8, "\"90m\"", "\"1 day 12 hours\""),
    (
        "{ column = \"gone\" }",
        9,
        "\"column:gone\"",
        "{ column = \"<name>\" }",
    ),
];

#[test]
fn mg_req_0384_standard_values() {
    let root = project(
        "standard-values",
        "[orders]\nfresh = \"36 hours\"\nwall_time = \"30 minutes\"\n",
    );
    let source = root.join("code/sources").join("shop.toml");
    write(&source, SOURCE);
    assert_eq!(validated(&root), (Vec::new(), Some(0)));

    // MG-REQ-1546.1: a value of a former version is an error at its line, with the form.
    for (value, line, former, form) in FORMER {
        write(&source, &SOURCE.replace(value, former));
        refuses(&root, ("code/sources/shop.toml", line), form);
    }
    write(&source, SOURCE);
    let (fresh, wall_time) = ("`\"1 day 12 hours\"`", "`\"1 hour 30 minutes\"`");
    for (option, value, form) in [
        ("fresh", "36h", fresh),
        ("fresh", "6 fortnights", fresh),
        ("wall_time", "30m", wall_time),
    ] {
        write(
            &folder(&root),
            &format!("[orders]\n{option} = \"{value}\"\n"),
        );
        refuses(&root, ("code/models/mergus.toml", 2), form);
    }
}

/// Checks that `validate` gives one error in `root`, at `place`, which shows `form`.
#[cfg(test)]
fn refuses(root: &Path, place: (&str, u64), form: &str) {
    let (events, code) = mergus(root, &["validate", "--json"]);
    assert_eq!(code, Some(1), "{events:?}");
    let errors = found(&events);
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (error, file, line, message) = &errors[0];
    assert_eq!(
        (error.as_str(), file.as_str(), *line),
        ("MG-0305", place.0, place.1)
    );
    assert!(message.contains(form), "{message}");
}
