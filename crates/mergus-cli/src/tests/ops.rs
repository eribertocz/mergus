//! MG-REQ-1101, MG-REQ-1102, MG-REQ-0277: the journal, the ops tables and the warning
//! `MG-1101` of a command run in a project.

mod audit;
mod audit_at;
mod diff;
mod lineage;
mod report;
mod run_status;
pub(super) mod status;
mod why;

use std::path::{Path, PathBuf};

use arrow::array::Array;
use arrow::util::display::array_value_to_string;
use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, Message, PortError, SqlText,
    SqlValue, Timestamp, sql,
};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimOperations, SimRandom};
use serde_json::Value;

use super::run::orders;
use super::{Outcome, ROOT, START, Setup, extended, nothing_kept, work};

/// The operations and the work folder of the project at [`ROOT`].
pub(super) fn settings() -> OpsSettings {
    OpsSettings::new(OpsPlace::in_project(Path::new(ROOT)), work(""), None)
}

/// Operations in a real SQLite file, whatever path the run asks for.
pub(super) struct FileOps {
    pub(super) file: PathBuf,
    engine: SimOperations,
}

impl FileOps {
    pub(super) fn new() -> Self {
        // The temporary directory of the workspace's target directory.
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        let file = super::publish::scratch::new_in(base, "cli-ops").join("operations.sqlite");
        let engine = SimOperations::in_file(Box::new(extended()), &file);
        Self { file, engine }
    }

    /// The operations of the project at [`ROOT`], and the files of who looks for them.
    fn seen(&self) -> (OpsSettings, SimFileSystem) {
        let settings = settings();
        let files = SimFileSystem::new();
        if RealFileSystem.exists(&self.file).unwrap() {
            let file = settings.place.file().unwrap();
            files.create_dir_all(file.parent().unwrap()).unwrap();
            files.write(file, b"").unwrap();
        }
        (settings, files)
    }

    /// Operations, open: what the tests of a command write in it.
    pub(super) fn store(&self) -> OpsStore {
        let clock = SimClock::new(1, Timestamp::from_unix_nanos(START), ClockFaults::default());
        OpsStore::open(self, &SimFileSystem::new(), &settings(), &clock).unwrap()
    }

    /// Every value of the first column of `sql`, as text.
    pub(super) fn strings(&self, sql: &SqlText) -> Vec<String> {
        let mut values = Vec::new();
        for batch in self.store().query(sql, &[]).unwrap() {
            let column = batch.column(0);
            values.extend((0..column.len()).map(|row| array_value_to_string(column, row).unwrap()));
        }
        values
    }

    /// The text of the audit log, empty when there is none.
    pub(super) fn audit(&self) -> String {
        let (settings, files) = self.seen();
        mergus_ops::audit_log(self, &files, &settings).unwrap()
    }

    /// Puts `lines` in the place of the audit log, as a hand could.
    pub(super) fn rewrite_audit(&self, lines: &[&str]) {
        let mut store = self.store();
        let log = store.table(&mergus_ops::tables::AUDIT_LOG);
        store.execute(&sql!("DELETE FROM {log}", log), &[]).unwrap();
        for (number, line) in (1..).zip(lines) {
            let row = [
                SqlValue::Integer(number),
                SqlValue::Text((*line).to_owned()),
            ];
            let insert = sql!("INSERT INTO {log} VALUES (?, ?)", log);
            store.execute(&insert, &row).unwrap();
        }
    }

    /// The report of `run_id`, if it has one.
    pub(super) fn report(&self, run_id: &str) -> Option<Value> {
        let (settings, files) = self.seen();
        mergus_ops::read_report(self, &files, &settings, run_id).unwrap()
    }
}

impl Database for FileOps {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.engine.connect(location)
    }

    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.engine.connect_own()
    }
}

/// Operations that cannot be opened.
pub(super) struct Locked;

impl Database for Locked {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Failed(Message::said("database is locked")))
    }
}

/// Runs `mergus <args>` on the orders project in `files`, its operations `ops`, and a real
/// DuckDB in memory.
fn run(files: &dyn FileSystem, args: &[&str], ops: &dyn Database) -> Outcome {
    run_seeded(files, args, ops, 7)
}

/// [`run`] with the random seed `seed`, which draws the run id.
fn run_seeded(files: &dyn FileSystem, args: &[&str], ops: &dyn Database, seed: u64) -> Outcome {
    let database = RealDatabase::new(Path::new("/nonexistent"));
    run_full(files, args, (ops, &database), seed)
}

/// Runs `mergus <args>` in [`ROOT`] of `files` with operations and the database of
/// `databases`, drawing identifiers from `seed`.
pub(super) fn run_full(
    files: &dyn FileSystem,
    args: &[&str],
    (ops, database): (&dyn Database, &dyn Database),
    seed: u64,
) -> Outcome {
    let random = SimRandom::new(seed);
    let setup = Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[("PATH", "/usr/bin")],
        random: &random,
        seed,
        terminal: false,
        input: None,
    };
    setup.run_with_ops_and_database(ops, database)
}

/// The journals left in the work folder.
pub(super) fn journals(files: &dyn FileSystem) -> Vec<PathBuf> {
    files
        .list_dir(&work("journal"))
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect()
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
        ops.strings(&sql!(
            "SELECT run_id || ' ' || command || ' ' || status || ' ' || exit_code FROM runs"
        )),
        [format!("{run_id} run succeeded 0")]
    );
    assert_eq!(
        ops.strings(&sql!("SELECT DISTINCT run_id FROM steps")),
        std::slice::from_ref(&run_id)
    );
    assert_eq!(ops.strings(&sql!("SELECT count(*) FROM steps")), ["3"]);
    let log = work("logs").join(format!("{run_id}.jsonl"));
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
        ops.strings(&sql!("SELECT command || ' ' || status FROM runs")),
        ["run succeeded"]
    );
}

#[test]
fn mg_req_1102_other_commands_write_no_journal() {
    let files = orders();
    let ops = FileOps::new();
    let outcome = run(&files, &["validate", "--json"], &ops);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    nothing_kept(&files);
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
        ops.strings(&sql!("SELECT code || ' ' || state FROM incidents")),
        ["MG-1101 open"]
    );
    assert_eq!(
        ops.strings(&sql!(
            "SELECT command || ' ' || status FROM runs ORDER BY command"
        )),
        ["run succeeded", "run succeeded"]
    );
}
