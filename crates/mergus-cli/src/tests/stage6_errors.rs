//! MG-REQ-0905: every failure of stage 6 ends the run with its own code and the exit code of
//! the table; a cancelled publication exits with code 7.

use mergus_ports::real::RealFileSystem;
use mergus_ports::{
    CancelToken, FileSystem as _, PortError, Process, ProcessCommand, ProcessOutput,
};
use mergus_sim::SimRandom;

use super::publish::{FakeMenura, lake, published, publishing, run_on};
use super::{Outcome, ROOT, Setup};

/// A Menura whose `integrity-checks` prints what Mergus cannot read.
struct GarbledMenura;

impl Process for GarbledMenura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        if command.args[0] == "migrate" {
            return FakeMenura.run(command);
        }
        Ok(ProcessOutput {
            code: Some(0),
            stdout: b"not a document".to_vec(),
            stderr: Vec::new(),
        })
    }
}

/// A Menura during which Ctrl-C comes: it sets the run's token, then answers.
struct CtrlCMenura(CancelToken);

impl Process for CtrlCMenura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        if command.args[0] != "migrate" {
            self.0.cancel();
        }
        FakeMenura.run(command)
    }
}

/// Runs `mergus run --json` on `files` with `process`, the run's token being `cancel`.
fn run_with(
    files: &dyn mergus_ports::FileSystem,
    database: &dyn mergus_ports::Database,
    process: &dyn Process,
    cancel: CancelToken,
) -> Outcome {
    let random = SimRandom::new(7);
    Setup {
        files,
        cwd: ROOT,
        args: &["run", "--json"],
        vars: &[("PATH", "/usr/bin")],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_with_process(database, process, cancel)
}

/// The one diagnostic of `outcome`, its code and its message.
fn diagnostic(outcome: &Outcome) -> (String, String) {
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    let text = |key: &str| diagnostics[0][key].as_str().unwrap().to_owned();
    (text("code"), text("message"))
}

/// MG-REQ-0905.1: a store that cannot be written ends the run with `MG-0902`, exit
/// code 3, retryable, naming the gold location and the operation.
#[test]
fn mg_req_0905_1_unusable_gold_exits_3() {
    let Some((gold, database)) = lake("unusable") else {
        return;
    };
    let files = publishing(&gold);
    // It breaks after its places were checked.
    let data = gold.join("data");
    RealFileSystem.remove_dir_all(&data).unwrap();
    RealFileSystem
        .write(&data, b"a file, not a directory")
        .unwrap();
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    let (code, message) = diagnostic(&outcome);
    assert_eq!(code, "MG-0902", "{outcome:?}");
    assert!(message.contains(&gold.display().to_string()), "{message}");
    assert!(message.contains("create"), "{message}");
    assert_eq!(outcome.exit, 3, "{outcome:?}");
    let finished = outcome.of("run_finished");
    assert_eq!(finished[0]["retryable"], true, "{outcome:?}");
    assert!(published(&files).is_none());
}

/// MG-REQ-0905.2: a Menura output Mergus cannot read ends the run with `MG-0207`, exit
/// code 1.
#[test]
fn mg_req_0905_2_unreadable_menura_output_is_mg_0207() {
    let Some((gold, database)) = lake("garbled") else {
        return;
    };
    let files = publishing(&gold);
    let outcome = run_with(&files, &database, &GarbledMenura, CancelToken::new());
    let (code, _) = diagnostic(&outcome);
    assert_eq!(code, "MG-0207", "{outcome:?}");
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert!(published(&files).is_none());
}

/// MG-REQ-0806.9: a test DuckDB cannot compute, in `checks` or in `warnings`, ends the run
/// with `MG-0808`, exit code 1, and nothing is published.
#[test]
fn mg_req_0806_a_test_that_cannot_be_computed_is_mg_0808() {
    for table in ["checks", "warnings"] {
        let Some((gold, database)) = lake(&format!("computed-{table}")) else {
            return;
        };
        let files = publishing(&gold);
        // An id and a letter are no number: `chr(120)` is `x`.
        let toml =
            format!("[orders.{table}]\nexpect = [\"CAST(concat(id, chr(120)) AS BIGINT) > 0\"]\n");
        let path = std::path::Path::new(ROOT).join("code/models/gold/sales/mergus.toml");
        files.write(&path, toml.as_bytes()).unwrap();
        let outcome = run_on(&files, &database, 7, &["run", "--json"]);
        let (code, message) = diagnostic(&outcome);
        assert_eq!(code, "MG-0808", "{table}: {outcome:?}");
        assert!(message.contains("model `orders`"), "{message}");
        assert!(message.contains("Conversion Error: "), "{message}");
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        assert!(outcome.of("published").is_empty(), "{outcome:?}");
        assert!(published(&files).is_none());
    }
}

/// MG-REQ-0905.4: Ctrl-C during stage 6 publishes nothing and exits with code 7.
#[test]
fn mg_req_0905_4_cancelled_publication_exits_7() {
    let Some((gold, database)) = lake("cancelled") else {
        return;
    };
    let files = publishing(&gold);
    let cancel = CancelToken::new();
    let outcome = run_with(&files, &database, &CtrlCMenura(cancel.clone()), cancel);
    assert_eq!(outcome.exit, 7, "{outcome:?}");
    assert!(outcome.of("diagnostic").is_empty(), "{outcome:?}");
    assert!(outcome.of("published").is_empty(), "{outcome:?}");
    assert!(published(&files).is_none());
}
