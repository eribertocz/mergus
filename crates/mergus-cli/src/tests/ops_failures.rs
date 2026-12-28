//! MG-REQ-0277, MG-REQ-1102.5: ops that cannot be written change neither the exit code nor
//! the publication, and warn `MG-1101` before `run_finished`.

use std::path::{Path, PathBuf};

use arrow::record_batch::RecordBatch;
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, FileSystem,
    LoadedExtension, Message, PortError, ResultColumn, SqlText, SqlValue, sql,
};
use serde_json::Value;

use super::ops::{FileOps, Locked, journals, run_full};
use super::project::ReadOnly;
use super::publish::{lake, published, publishing};
use super::run::orders;
use super::{Outcome, ROOT};

/// A database in memory that fails each statement that holds the text, with no kind: an ops
/// database whose transactions cannot be committed, for `COMMIT`.
pub(super) struct Failing(pub(super) RealDatabase, pub(super) &'static str);

/// A connection of [`Failing`].
struct FailingConnection(Box<dyn DatabaseConnection>, &'static str);

impl Database for Failing {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let inner = self.0.connect(&DatabaseLocation::InMemory)?;
        Ok(Box::new(FailingConnection(inner, self.1)))
    }
}

impl DatabaseConnection for FailingConnection {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self(self.0.connect_again()?, self.1)))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        if sql.as_str().contains(self.1) {
            return Err(PortError::Failed(Message::said("No space left on device")));
        }
        self.0.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.0.query_arrow(sql, params)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.0.describe(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.0.append_arrow(table, batch)
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.0.attach_ducklake(catalog)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.0.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.0.loaded_extensions()
    }
}

/// The diagnostics `MG-1101` of `outcome`.
fn warnings(outcome: &Outcome) -> Vec<Value> {
    outcome
        .of("diagnostic")
        .into_iter()
        .filter(|event| event["code"] == "MG-1101")
        .collect()
}

/// Checks that the last two events are the warning `MG-1101` and `run_finished` with exit
/// code 0, and that the sequence numbers follow one another.
fn warned_before_finished(outcome: &Outcome) {
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let events = outcome.events();
    let last = events.last().unwrap();
    assert_eq!(
        (&last["type"], &last["exit_code"]),
        (&"run_finished".into(), &0.into())
    );
    let warning = &events[events.len() - 2];
    assert_eq!(warning["code"], "MG-1101", "{outcome:?}");
    assert_eq!(warning["severity"], "warning");
    let sequences: Vec<i64> = events
        .iter()
        .map(|e| e["sequence"].as_i64().unwrap())
        .collect();
    assert!(
        sequences.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "{sequences:?}"
    );
}

#[test]
fn mg_req_0277_ops_failure_does_not_block_publication() {
    let Some((gold, database)) = lake("ops-locked") else {
        return;
    };
    let files = publishing(&gold);
    let outcome = run_full(&files, &["run", "--json"], (&Locked, &database), 7);
    warned_before_finished(&outcome);
    // The pointer names the manifest the run published.
    let manifest = published(&files, &gold).expect("a manifest is published");
    assert_eq!(
        outcome.of("published")[0]["manifest_id"],
        manifest.manifest_id.as_str(),
        "{outcome:?}"
    );
    assert_eq!(journals(&files).len(), 1);
}

#[test]
fn mg_req_0277_failed_commit_warns_before_run_finished() {
    let files = orders();
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let outcome = run_full(
        &files,
        &["run", "--json"],
        (
            &Failing(RealDatabase::new(Path::new("")), "COMMIT"),
            &database,
        ),
        7,
    );
    warned_before_finished(&outcome);
    let message = warnings(&outcome)[0]["message"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(message.contains("No space left on device"), "{message}");
    // The journal is kept with its incident, and the next run loads it.
    let kept = journals(&files);
    assert_eq!(kept.len(), 1);
    let ops = FileOps::new();
    let later = run_full(&files, &["run"], (&ops, &database), 8);
    assert_eq!(later.exit, 0, "{later:?}");
    assert_eq!(journals(&files), Vec::<PathBuf>::new());
    assert_eq!(
        ops.strings(&sql!("SELECT code FROM incidents")),
        ["MG-1101"]
    );
}

#[test]
fn mg_req_1102_unwritable_ops_directory_warns_once() {
    let files = ReadOnly {
        inner: orders(),
        changes: std::sync::Mutex::new(Vec::new()),
    };
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let ops = FileOps::new();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    let found = warnings(&outcome);
    assert_eq!(found.len(), 1, "{outcome:?}");
    let message = found[0]["message"].as_str().unwrap();
    let dir = Path::new(ROOT)
        .join(".mergus")
        .join("ops")
        .display()
        .to_string();
    assert!(message.contains(&format!("`{dir}`")), "{message}");
    assert!(message.contains("goes on without"), "{message}");
    // The warning follows `run_started`; nothing is recorded.
    assert_eq!(outcome.events()[1]["code"], "MG-1101");
    assert!(
        !files
            .inner
            .exists(&Path::new(ROOT).join(".mergus").join("ops"))
            .unwrap()
    );
    assert!(
        !mergus_ports::real::RealFileSystem
            .exists(&ops.file)
            .unwrap()
    );
}
