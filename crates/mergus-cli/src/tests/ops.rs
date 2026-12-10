//! MG-REQ-1101, MG-REQ-1102, MG-REQ-0277: the journal, the ops tables and the warning
//! `MG-1101` of a command run in a project.

use std::path::{Path, PathBuf};

use arrow::array::{Array, StringArray};
use mergus_ports::Random;
use mergus_ports::real::{RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError};
use mergus_sim::SimRandom;
use serde_json::Value;

use super::run::orders;
use super::{Outcome, ROOT, Setup};

/// An ops database in a real file, whatever path the run asks for.
struct FileOps {
    file: PathBuf,
    database: RealDatabase,
}

impl FileOps {
    fn new() -> Self {
        // The temporary directory of the workspace's target directory.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("cli-ops-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem.create_dir_all(&dir).unwrap();
        Self {
            file: dir.join("ops.duckdb"),
            database: RealDatabase::new(&dir),
        }
    }

    /// Every value of the first column of `sql`, as text.
    fn strings(&self, sql: &str) -> Vec<String> {
        let mut connection = self.connect(&DatabaseLocation::InMemory).unwrap();
        // The catalog of `ops.duckdb` is named `ops`, as its schema.
        connection.execute("USE ops.ops", &[]).unwrap();
        let text = format!("SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({sql})");
        let mut values = Vec::new();
        for batch in connection.query_arrow(&text, &[]).unwrap() {
            let column = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            values.extend((0..column.len()).map(|row| column.value(row).to_owned()));
        }
        values
    }
}

impl Database for FileOps {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.database
            .connect(&DatabaseLocation::File(self.file.clone()))
    }
}

/// An ops database another process holds.
struct Locked;

impl Database for Locked {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Failed("Could not set lock on file".to_owned()))
    }
}

/// Runs `mergus <args>` on the orders project in `files`, its ops database `ops`, and a real
/// DuckDB in memory.
fn run(files: &dyn FileSystem, args: &[&str], ops: &dyn Database) -> Outcome {
    run_seeded(files, args, ops, 7)
}

/// [`run`] with the random seed `seed`, which draws the run id.
fn run_seeded(files: &dyn FileSystem, args: &[&str], ops: &dyn Database, seed: u64) -> Outcome {
    let random = SimRandom::new(seed);
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let setup = Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed,
        terminal: false,
        input: None,
    };
    setup.run_with_ops_and_database(ops, &database)
}

/// The journals left in the ops directory.
fn journals(files: &dyn FileSystem) -> Vec<PathBuf> {
    files
        .list_dir(&Path::new(ROOT).join(".mergus/ops/journal"))
        .unwrap_or_default()
}

#[test]
fn mg_req_1101_run_id_of_events_journal_log_and_ops_rows() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["run", "--json"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let run_id = outcome.events()[0]["run_id"].as_str().unwrap().to_owned();
    assert!(
        outcome
            .events()
            .iter()
            .all(|event| event["run_id"] == run_id.as_str())
    );
    // The journal was loaded, then deleted.
    assert_eq!(journals(&files), Vec::<PathBuf>::new());
    assert_eq!(
        ops.strings(
            "SELECT run_id || ' ' || command || ' ' || status || ' ' || exit_code FROM runs"
        ),
        [format!("{run_id} run succeeded 0")]
    );
    assert_eq!(
        ops.strings("SELECT DISTINCT run_id FROM steps"),
        std::slice::from_ref(&run_id)
    );
    assert_eq!(ops.strings("SELECT count(*) FROM steps"), ["3"]);
    let log = Path::new(ROOT).join(format!(".mergus/ops/logs/{run_id}.jsonl"));
    let log = String::from_utf8(files.read(&log).unwrap()).unwrap();
    for line in log.lines() {
        let line: Value = serde_json::from_str(line).unwrap();
        assert_eq!(line["run_id"], run_id.as_str());
    }
}

#[test]
fn mg_req_1102_run_without_json_writes_its_journal() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["run"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(
        ops.strings("SELECT command || ' ' || status FROM runs"),
        ["run succeeded"]
    );
}

#[test]
fn mg_req_1102_other_commands_write_no_journal() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["validate", "--json"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert!(!files.exists(&Path::new(ROOT).join(".mergus")).unwrap());
    assert!(!RealFileSystem.exists(&ops.file).unwrap());
}

#[test]
fn mg_req_0277_locked_ops_keeps_the_exit_code_and_warns() {
    let files = orders();
    let outcome = run(&files, &["run", "--json"], &Locked);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let events = outcome.events();
    let last = events.last().unwrap();
    assert_eq!(last["type"], "run_finished");
    assert_eq!(last["exit_code"], 0);
    let warning = &events[events.len() - 2];
    assert_eq!(warning["type"], "diagnostic");
    assert_eq!(warning["code"], "MG-1101");
    assert_eq!(warning["severity"], "warning");
    let sequences: Vec<i64> = events
        .iter()
        .map(|event| event["sequence"].as_i64().unwrap())
        .collect();
    assert!(
        sequences.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "{sequences:?}"
    );
    // The journal is kept, with the incident and `run_finished`; a later command loads it.
    let kept = journals(&files);
    assert_eq!(kept.len(), 1);
    let text = String::from_utf8(files.read(&kept[0]).unwrap()).unwrap();
    assert!(text.contains("\"kind\":\"incident\""), "{text}");
    let ops = FileOps::new();
    let later = run_seeded(&files, &["run"], &ops, 8);
    assert_eq!(later.exit, 0, "{later:?}");
    assert_eq!(journals(&files), Vec::<PathBuf>::new());
    assert_eq!(
        ops.strings("SELECT code || ' ' || state FROM incidents"),
        ["MG-1101 open"]
    );
    assert_eq!(
        ops.strings("SELECT command || ' ' || status FROM runs ORDER BY command"),
        ["run succeeded", "run succeeded"]
    );
}
