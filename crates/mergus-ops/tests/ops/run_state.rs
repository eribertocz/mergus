//! MG-REQ-1316.2 to .5: how a run goes, read from the work folder and operations without changing them.

#[cfg(test)]
use crate::common;

use std::path::Path;

use common::{FILES, RUN, database, finalize, finished, settings, started, temp_root};
use mergus_ops::{Journal, JournalLock, LineKind, OpsError, RunState, run_state};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, Timestamp,
};
use serde_json::json;

const AT: &str = "2026-11-22T23:15:14.000Z";

/// A database that others write all the time.
struct Held;

impl Database for Held {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Conflict(format!("{location:?}")))
    }
}

#[cfg(test)]
/// A `step_started` event of `RUN`.
fn step_started(step_id: &str, model: &str, at: &str) -> serde_json::Value {
    common::event(
        RUN,
        "step_started",
        2,
        at,
        json!({"step_id": step_id, "model": model, "engine": "duckdb"}),
    )
}

#[test]
fn mg_req_1316_run_state_reads_lock_journal_and_runs() {
    let root = temp_root("run-state");
    let settings = settings(&root);
    let db = database();
    // An unknown run creates nothing.
    assert_eq!(run_state(&FILES, &db, &settings, RUN).unwrap(), None);
    assert!(!FILES.exists(&settings.work).unwrap());

    // Running: its lock is held; an incomplete last line is ignored.
    let lock = JournalLock::take(&FILES, &settings, RUN).unwrap().unwrap();
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    let late = "2026-11-22T23:15:15.000Z";
    journal
        .append(LineKind::Event, &step_started("s2", "orders", late))
        .unwrap();
    journal
        .append(LineKind::Event, &step_started("s1", "customers", AT))
        .unwrap();
    // Another model with the same code and the same inputs, whose step ended.
    let invoices = step_started("s2", "invoices", late);
    journal.append(LineKind::Event, &invoices).unwrap();
    let ended = json!({"step_id": "s2", "model": "invoices"});
    let ended = common::event(RUN, "step_finished", 5, late, ended);
    journal.append(LineKind::Event, &ended).unwrap();
    let path = journal.path().to_path_buf();
    append_raw(&path, "{\"kind\": \"event\", \"da");
    let running = run_state(&FILES, &db, &settings, RUN).unwrap().unwrap();
    assert_eq!(running.status, "running");
    assert_eq!(running.command.as_deref(), Some("run"));
    let steps: Vec<&str> = running
        .current_steps
        .iter()
        .map(|s| s.model.as_str())
        .collect();
    assert_eq!(steps, ["customers", "orders"]);

    // Crashed: the lock is free and the journal has no `run_finished`.
    drop(lock);
    let crashed = run_state(&FILES, &db, &settings, RUN).unwrap().unwrap();
    assert_eq!(
        (crashed.status.as_str(), crashed.exit_code),
        ("crashed", None)
    );
    assert!(crashed.current_steps.is_empty());
    assert!(!FILES.exists(common::file(&settings)).unwrap());
    loaded(&root, &path);
}

#[cfg(test)]
/// Loaded and deleted, with no report: the `runs` row of the run at `root`, read-only, or
/// `MG-REQ-1316.3`'s busy one; `path` is its crashed journal.
fn loaded(root: &Path, path: &Path) {
    let (settings, db) = (settings(root), database());
    FILES.write(path, b"").unwrap();
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    let now = Timestamp::from_unix_nanos(common::NOW);
    finalize(&settings, journal, &finished(RUN, AT, 1), now);
    let row = run_state(&FILES, &db, &settings, RUN).unwrap().unwrap();
    assert_eq!((row.status.as_str(), row.exit_code), ("failed", Some(1)));
    assert_eq!(row.environment.as_deref(), Some("prod"));

    // MG-REQ-1316.3: others write in it all the time.
    let busy = run_state(&FILES, &Held, &settings, RUN).unwrap_err();
    assert!(
        matches!(
            busy,
            OpsError::Database {
                source: PortError::Conflict(_),
                ..
            }
        ),
        "{busy:?}"
    );
}

#[cfg(test)]
/// Appends `text`, without a line ending, to the file at `path`.
fn append_raw(path: &Path, text: &str) {
    let mut bytes = FILES.read(path).unwrap();
    bytes.extend_from_slice(text.as_bytes());
    FILES.write(path, &bytes).unwrap();
}

#[test]
fn mg_req_1316_report_comes_before_the_journal() {
    // MG-REQ-1316.2: once the lock is free the report gives the status; a journal that cannot
    // be read is not needed.
    let root = temp_root("run-state-report");
    let settings = settings(&root);
    FILES.create_dir_all(&settings.journal(RUN)).unwrap();
    let report = json!({"run_id": RUN, "status": "failed", "exit_code": 2, "command": "run"});
    common::keep_report(&root, RUN, &report);
    let state = run_state(&FILES, &database(), &settings, RUN)
        .unwrap()
        .unwrap();
    assert_eq!(
        (state.status.as_str(), state.exit_code),
        ("failed", Some(2))
    );
    assert_eq!(state.report, Some(report));
}

/// The document of a run says how it ended, once it did: a code is not there while it runs, nor when
/// it crashed.
#[test]
fn mg_req_1316_5_the_document_says_how_the_run_ended() {
    let of = |status: &str, timed_out| {
        let state = RunState {
            status: status.to_owned(),
            exit_code: Some(7),
            command: Some("run".to_owned()),
            ..RunState::default()
        };
        state.document(RUN, timed_out)
    };
    for (status, code) in [
        ("running", json!(null)),
        ("crashed", json!(null)),
        ("succeeded", json!(7)),
        ("failed", json!(7)),
    ] {
        let document = of(status, status == "running").unwrap();
        let document = document.value();
        let said = document.get("exit_code").cloned().unwrap_or_default();
        assert_eq!((&document["status"], said), (&json!(status), code));
        assert_eq!(document["timed_out"], json!(status == "running"));
    }
    assert!(of("other", false).is_err());
}
