//! MG-REQ-0105: what the binary prints is compared with snapshots: the diagnostics of a
//! project with errors, the output of its commands for a person and the events of `--json`.
//! What changes from one run, release or system to the next is replaced by its name in angle
//! brackets. A change of the rest is accepted by reviewing the change of its `.snap` file.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mergus_ports::real::RealProcess;
use mergus_ports::{Process, ProcessCommand};
use serde_json::Value;

use crate::support::{new_project, work_of, write};

/// The members of an event that hold another value in each run or on each system.
const CHANGING: [&str; 5] = ["actor", "bytes", "duration_ms", "run_id", "timestamp"];

/// A project with an error in its layout and two in its configuration.
const BROKEN: [(&str, &str); 5] = [
    (
        "code/project.toml",
        "name = \"shop\"\nnmae = 1\n\n[limits]\nwall_time = \"soon\"\n",
    ),
    (
        "code/models/2orders.model.yaml",
        "pauta: 1\nname: intermediate.2orders\ncode: {duckdb: 2orders.sql}\n\
         columns: {id: int32}\n",
    ),
    ("code/models/2orders.sql", "SELECT 1 AS id\n"),
    (
        "code/models/totals.model.yaml",
        "pauta: 1\nname: intermediate.totals\ncode: {duckdb: totals.sql}\n\
         columns: {id: int32}\n",
    ),
    ("code/models/totals.sql", "SELECT id FROM ordres\n"),
];

/// A project of two models, one reading the other.
const SHOP: [(&str, &str); 5] = [
    ("code/project.toml", "name = \"shop\"\n"),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         columns: {id: int64, amount: float64}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1::BIGINT AS id, 2.5::DOUBLE AS amount\n",
    ),
    (
        "code/models/totals.model.yaml",
        "pauta: 1\nname: intermediate.totals\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: totals.sql}\ncolumns: {total: float64}\n",
    ),
    (
        "code/models/totals.sql",
        "SELECT sum(amount) AS total FROM orders\n",
    ),
];

/// A project named `shop` with the files `files`, in a directory of its own.
#[cfg(test)]
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = new_project(&format!("snapshots-{name}")).with_file_name("shop");
    for (path, text) in files {
        write(&root.join(path), text);
    }
    root
}

/// `text` with each word of 64 hexadecimal digits as `<hash>`: the version of Mergus is part
/// of what a plan and a step hash.
#[cfg(test)]
fn without_hashes(text: &str) -> String {
    let is_hash = |word: &str| word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit());
    text.split_inclusive(|character: char| !character.is_alphanumeric())
        .map(|piece| {
            let word = piece.trim_end_matches(|character: char| !character.is_alphanumeric());
            match is_hash(word) {
                true => piece.replace(word, "<hash>"),
                false => piece.to_owned(),
            }
        })
        .collect()
}

/// What the binary prints for a person with each of `commands` in `root`: the command, its
/// exit code, its standard output and its standard error.
#[cfg(test)]
fn printed(root: &Path, commands: &[&[&str]]) -> String {
    let mut shown = String::new();
    for args in commands {
        let (code, stdout, stderr) = mergus(root, args);
        let _ = writeln!(shown, "$ mergus {}\nexit code {code}", args.join(" "));
        // A path is written with the separator of the system.
        let output = format!("{stdout}{stderr}").replace('\\', "/");
        shown.push_str(&without_hashes(&output));
        shown.push('\n');
    }
    shown
}

/// The events the binary prints with `args` in `root`, one per line, the members in
/// [`CHANGING`] replaced.
#[cfg(test)]
fn events(root: &Path, args: &[&str]) -> String {
    let (_, stdout, _) = mergus(root, args);
    let mut shown = String::new();
    for line in stdout.lines() {
        let mut event: Value = serde_json::from_str(line).unwrap();
        for name in CHANGING {
            if let Some(member) = event.get_mut(name) {
                *member = Value::from(format!("<{name}>"));
            }
        }
        let event = serde_json::to_string_pretty(&event).unwrap();
        shown.push_str(&without_hashes(&event));
        shown.push('\n');
    }
    shown
}

/// Runs the binary with `args` in `root`: its exit code, its standard output and its standard
/// error.
#[cfg(test)]
fn mergus(root: &Path, args: &[&str]) -> (i32, String, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        // A trace of who runs the tests is not theirs (MG-REQ-1458.1).
        env: [("NO_COLOR", "1"), ("TRACEPARENT", "")]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .to_vec(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    // The work folder is in the cache of who runs the tests (MG-REQ-0540).
    let work = work_of(root).display().to_string();
    let text = |bytes| String::from_utf8(bytes).unwrap().replace(&work, "<work>");
    (
        output.code.unwrap(),
        text(output.stdout),
        text(output.stderr),
    )
}

#[test]
fn mg_req_0105_diagnostics_snapshots() {
    let root = project("broken", &BROKEN);
    insta::assert_snapshot!("diagnostics", printed(&root, &[&["validate"]]));
    insta::assert_snapshot!("diagnostics_json", events(&root, &["validate", "--json"]));
}

#[test]
fn mg_req_0105_cli_output_snapshots() {
    let root = project("output", &SHOP);
    let commands: [&[&str]; 8] = [
        &["validate"],
        &["ls", "+intermediate.totals"],
        &["explain", "intermediate.totals"],
        &["plan"],
        &["run"],
        &["explain", "MG-0304"],
        &["status"],
        &["valdate"],
    ];
    insta::assert_snapshot!("cli_output", printed(&root, &commands));
}

#[test]
fn mg_req_0105_events_snapshot() {
    let root = project("events", &SHOP);
    insta::assert_snapshot!("run_events", events(&root, &["run", "--json"]));
}
