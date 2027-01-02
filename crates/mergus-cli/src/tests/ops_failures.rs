//! MG-REQ-0277, MG-REQ-1102.5: ops that cannot be written change neither the exit code nor
//! the publication, and warn `MG-1101` before `run_finished`.

use std::path::PathBuf;

use arrow::record_batch::RecordBatch;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, FileSystem,
    LoadedExtension, Message, PortError, ResultColumn, SqlText, SqlValue, sql,
};
use serde_json::Value;

use super::ops::{FileOps, Locked, journals, run_full};
use super::project::ReadOnly;
use super::publish::{lake, published, publishing};
use super::run::orders;
use super::{Outcome, extended, nothing_kept, worked};
use mergus_sim::SimOperations;

/// A database that fails each statement and each table given rows that hold the text, with no kind.
pub(super) struct Failing(pub(super) Box<dyn Database>, pub(super) &'static str);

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
        if table.contains(self.1) {
            return Err(PortError::Failed(Message::said("No space left on device")));
        }
        self.0.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.0.attach_ducklake(catalog, access)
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
    let manifest = published(&files).expect("a manifest is published");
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
    let operations = SimOperations::in_memory(Box::new(extended()));
    let uncommitted = Failing(Box::new(operations), "COMMIT");
    let database = extended();
    let outcome = run_full(&files, &["run", "--json"], (&uncommitted, &database), 7);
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
fn mg_req_1102_unwritable_work_folder_warns_once() {
    let files = ReadOnly {
        inner: orders(),
        changes: std::sync::Mutex::new(Vec::new()),
    };
    let database = extended();
    let ops = FileOps::new();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    let found = warnings(&outcome);
    assert_eq!(found.len(), 1, "{outcome:?}");
    let message = found[0]["message"].as_str().unwrap();
    let dir = worked("journal");
    assert!(message.contains(&format!("`{dir}`")), "{message}");
    assert!(message.contains("goes on without"), "{message}");
    // The warning follows `run_started`; nothing is recorded.
    assert_eq!(outcome.events()[1]["code"], "MG-1101");
    nothing_kept(&files.inner);
    assert!(
        !mergus_ports::real::RealFileSystem
            .exists(&ops.file)
            .unwrap()
    );
}
