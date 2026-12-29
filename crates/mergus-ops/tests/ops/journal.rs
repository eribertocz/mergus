//! The journal: written first, loaded by the finalizer or by the next run
//! (MG-REQ-1101, MG-REQ-1102, MG-REQ-0276, MG-REQ-0277).

#[cfg(test)]
use crate::common;

use std::path::{Path, PathBuf};

use common::{
    FILES, RUN, clock, clock_at, database, finalize, finished, reopen, settings, started, step,
    strings, temp_root,
};
use mergus_ops::{
    Field, Journal, JournalLines, JournalLock, Level, LineKind, Log, Name, OpsError, OpsSettings,
    journal_locked, load_incident, prepare, recover,
};
use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, FileSystem, Keychain, Message,
    PortError, Timestamp, quote_identifier, sql,
};
use mergus_security::KEYCHAIN_SERVICE;
use mergus_security::Witness;
use mergus_sim::SimKeychain;
use serde_json::{Value, json};

const OTHER: &str = "0af7651916cd43dd8448eb211c80319c";
const AT: &str = "2026-11-22T23:15:14.000Z";

#[cfg(test)]
/// The lines of the journal file at `path`.
fn lines(path: &Path) -> Vec<Value> {
    String::from_utf8(FILES.read(path).unwrap())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[cfg(test)]
/// The journal of a run that crashed after one step: no `run_finished`.
fn crashed(root: &Path, settings: &OpsSettings) -> PathBuf {
    let mut journal = Journal::create(&FILES, settings, OTHER, None).unwrap();
    journal
        .append(LineKind::Event, &started(OTHER, AT))
        .unwrap();
    // Each line is on disk as soon as it is appended.
    assert_eq!(lines(journal.path()).len(), 1);
    journal
        .append(LineKind::Step, &step(OTHER, "orders", 3, AT))
        .unwrap();
    let kept = journal.close();
    let line = json!({"kind": "step", "data": step(OTHER, "orders", 3, AT)});
    assert_eq!(lines(&kept)[1], line);
    let expected = root.join("work/journal").join(format!("{OTHER}.jsonl"));
    assert_eq!(kept, expected);
    kept
}

#[test]
fn mg_req_1102_journal_survives_crash() {
    let root = temp_root("crash");
    let settings = settings(&root);
    let kept = crashed(&root, &settings);
    let copy = FILES.read(&kept).unwrap();

    // The next run loads it first, then deletes it.
    let recovery = recover(&database(), &FILES, &settings, RUN, &clock()).unwrap();
    assert_eq!(recovery.loaded, std::slice::from_ref(&kept));
    assert!(!FILES.exists(&kept).unwrap());
    let mut store = reopen(&root);
    let run = sql!(
        "SELECT run_id || ' ' || command || ' ' || status || ' ' \
               || coalesce(CAST(exit_code AS VARCHAR), 'null') FROM runs"
    );
    assert_eq!(
        strings(&mut store, &run),
        [format!("{OTHER} run crashed null")]
    );
    let steps = sql!("SELECT model || ' ' || \"rows\" FROM steps");
    assert_eq!(strings(&mut store, &steps), ["orders 3"]);
    drop(store);

    // Loading it twice adds no row twice.
    FILES.write(&kept, &copy).unwrap();
    recover(&database(), &FILES, &settings, RUN, &clock()).unwrap();
    let mut store = reopen(&root);
    for rows in [
        sql!("SELECT count(*) FROM runs"),
        sql!("SELECT count(*) FROM steps"),
    ] {
        assert_eq!(strings(&mut store, &rows), ["1"], "{rows}");
    }
    drop(store);
    locked_journals(&settings);
}

#[cfg(test)]
/// MG-REQ-1102.4 and .6: a journal whose lock a live command holds is skipped, and loaded once
/// the lock is released; only its owner deletes its lock file, and recovery deletes a free
/// lock file with no journal only when it is more than 24 hours old.
fn locked_journals(settings: &OpsSettings) {
    let held = JournalLock::take(&FILES, settings, OTHER).unwrap().unwrap();
    assert!(
        JournalLock::take(&FILES, settings, OTHER)
            .unwrap()
            .is_none()
    );
    assert!(journal_locked(&FILES, settings, OTHER).unwrap());
    let mut journal = Journal::create(&FILES, settings, OTHER, None).unwrap();
    journal
        .append(LineKind::Event, &started(OTHER, AT))
        .unwrap();
    let live = journal.close();
    let now = clock();
    let recovery = recover(&database(), &FILES, settings, RUN, &now).unwrap();
    assert_eq!(recovery.skipped, std::slice::from_ref(&live));
    assert!(recovery.loaded.is_empty());
    assert!(FILES.exists(&live).unwrap());

    // Its owner crashed: the lock is free, the journal is loaded and deleted, and the lock
    // file stays until it is old.
    drop(held);
    assert!(!journal_locked(&FILES, settings, OTHER).unwrap());
    let lock_file = settings.journal_lock(OTHER);
    let recovery = recover(&database(), &FILES, settings, RUN, &now).unwrap();
    assert_eq!(recovery.loaded, [live]);
    assert!(FILES.exists(&lock_file).unwrap());
    let modified = FILES.entry(&lock_file).unwrap().modified.unix_nanos();
    let hours = |count: i128| Timestamp::from_unix_nanos(modified + count * 3_600_000_000_000);
    recover(&database(), &FILES, settings, RUN, &clock_at(hours(23))).unwrap();
    assert!(FILES.exists(&lock_file).unwrap());
    recover(&database(), &FILES, settings, RUN, &clock_at(hours(25))).unwrap();
    assert!(!FILES.exists(&lock_file).unwrap());

    // A lock tested without being held leaves no file; its owner deletes it on release.
    assert!(!journal_locked(&FILES, settings, OTHER).unwrap());
    assert!(!FILES.exists(&lock_file).unwrap());
    let owned = JournalLock::take(&FILES, settings, OTHER).unwrap().unwrap();
    assert!(FILES.exists(&lock_file).unwrap());
    owned.release(&FILES);
    assert!(!FILES.exists(&lock_file).unwrap());
}

#[test]
fn mg_req_1102_journals_load_oldest_first() {
    let root = temp_root("oldest");
    let settings = settings(&root);
    // Two journals of the same run: the one loaded last replaces the rows of the other. The
    // newer one is named first, so name order would load it first.
    let older = settings.journals().join(format!("{OTHER}-b.jsonl"));
    let newer = settings.journals().join(format!("{OTHER}-a.jsonl"));
    FILES.create_dir_all(&settings.journals()).unwrap();
    for (path, command) in [(&older, "backfill"), (&newer, "run")] {
        let mut event = started(OTHER, AT);
        event["command"] = json!(command);
        let line = json!({"kind": "event", "data": event});
        FILES.write(path, format!("{line}\n").as_bytes()).unwrap();
        // Let the clock of the file system move on between the two files.
        drop(reopen(&root));
    }
    let older_time = FILES.entry(&older).unwrap().modified;
    assert!(older_time < FILES.entry(&newer).unwrap().modified);
    let recovery = recover(&database(), &FILES, &settings, RUN, &clock()).unwrap();
    assert_eq!(recovery.loaded, [older, newer]);
    let mut store = reopen(&root);
    assert_eq!(
        strings(&mut store, &sql!("SELECT command FROM runs")),
        ["run"]
    );
}

#[test]
fn mg_req_1102_finalizer_loads_then_deletes_the_journal() {
    let root = temp_root("finalizer");
    let settings = settings(&root);
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    let end = finished(RUN, "2026-11-22T23:15:16.000Z", 0);
    finalize(&settings, journal, &end, clock().now());
    let mut store = reopen(&root);
    let mine = sql!(
        "SELECT status || ' ' || exit_code || ' ' || duration_ms || ' ' \
                || CAST(finished_at AS VARCHAR) FROM runs"
    );
    let expected = ["succeeded 0 1500 2026-11-22 23:15:16"];
    assert_eq!(strings(&mut store, &mine), expected);
}

#[test]
fn mg_req_1101_run_id_everywhere() {
    let root = temp_root("run-id");
    let settings = settings(&root);
    let clock = clock();
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    journal
        .append(LineKind::Step, &step(RUN, "orders", 2, AT))
        .unwrap();
    for line in lines(journal.path()) {
        assert_eq!(line["data"]["run_id"], RUN, "{line}");
    }
    let mut log = Log::new(&FILES, &clock, &settings, RUN);
    let model = Field::Name(Name::new("orders").unwrap());
    let fields = [(Name::new("model").unwrap(), model)];
    let event = Name::new("step_finished").unwrap();
    log.write(Level::Info, &event, &fields).unwrap();
    for line in lines(&settings.log(RUN)) {
        assert_eq!(line["run_id"], RUN, "{line}");
    }
    finalize(&settings, journal, &finished(RUN, AT, 0), clock.now());
    let mut store = reopen(&root);
    for sql in [
        sql!("SELECT DISTINCT run_id FROM runs"),
        sql!("SELECT DISTINCT run_id FROM steps"),
    ] {
        assert_eq!(strings(&mut store, &sql), [RUN], "{sql}");
    }
}

#[test]
fn mg_req_1101_a_row_of_another_run_is_refused() {
    let text = format!(
        "{}\n{}\n",
        json!({"kind": "event", "data": started(RUN, AT)}),
        json!({"kind": "step", "data": step(OTHER, "orders", 1, AT)})
    );
    let foreign = JournalLines::parse("j", &text);
    assert!(
        matches!(foreign, Err(OpsError::Journal { line: 2, .. })),
        "{foreign:?}"
    );
}

#[test]
fn mg_req_0276_ops_tables_hold_no_secret_or_pii() {
    let root = temp_root("secret");
    let settings = settings(&root);
    let witness = Witness::new();
    let keychain = SimKeychain::with_entries([(KEYCHAIN_SERVICE, "erp", "hunter2-erp-password")]);
    let read = witness
        .keychain(&keychain)
        .get(KEYCHAIN_SERVICE, "erp")
        .unwrap();
    assert_eq!(read.as_deref(), Some("hunter2-erp-password"));
    let mut journal = Journal::create(&FILES, &settings, RUN, Some(&witness)).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    let leaking = step(RUN, "hunter2-erp-password", 1, AT);
    let refused = journal.append(LineKind::Step, &leaking);
    assert!(
        matches!(refused, Err(OpsError::SecretLeak(_))),
        "{refused:?}"
    );
    assert!(
        !String::from_utf8(FILES.read(journal.path()).unwrap())
            .unwrap()
            .contains("hunter2")
    );
    finalize(&settings, journal, &finished(RUN, AT, 0), clock().now());
    let mut store = reopen(&root);
    for table in mergus_ops::tables::TABLES {
        let name = table.name;
        let table = quote_identifier(name);
        let sql = sql!(
            "SELECT count(*) FROM {table} t WHERE CAST(t AS VARCHAR) LIKE '%hunter2%'",
            table
        );
        assert_eq!(strings(&mut store, &sql), ["0"], "{name}");
    }
}

#[cfg(test)]
/// A database that cannot be opened, as when its disk fails.
struct Locked;

#[cfg(test)]
impl Database for Locked {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Failed(Message::said(format!(
            "Could not set lock on file {location:?}"
        ))))
    }
}

#[test]
fn mg_req_0277_ops_failure_does_not_block_publication() {
    let root = temp_root("locked");
    let settings = settings(&root);
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    journal
        .append(LineKind::Step, &step(RUN, "orders", 2, AT))
        .unwrap();
    let end = finished(RUN, AT, 0);
    let pending = [(LineKind::Event, end.clone())];
    let failed = prepare(
        &Locked,
        &FILES,
        &settings,
        journal.path(),
        &pending,
        &clock(),
    );
    let Err(error) = failed else {
        panic!("the locked database was written")
    };
    // The caller keeps the journal and records the incident in it.
    let text = String::from_utf8(FILES.read(journal.path()).unwrap()).unwrap();
    let affected = JournalLines::parse("j", &text).unwrap().tables();
    assert_eq!(affected, ["operations.runs", "operations.steps"]);
    let incident = load_incident(RUN, &error.to_string(), &affected, AT);
    journal.append(LineKind::Incident, &incident).unwrap();
    journal.append(LineKind::Event, &end).unwrap();
    let kept = journal.close();
    assert!(FILES.exists(&kept).unwrap());

    // A later run loads it, with its incident.
    let now = clock();
    let recovery = recover(&database(), &FILES, &settings, OTHER, &now).unwrap();
    assert_eq!(recovery.loaded, [kept]);
    let mut store = reopen(&root);
    let incidents = sql!(
        "SELECT code || ' ' || state || ' ' || affected_tables || ' ' || run_id \
                     FROM incidents"
    );
    let expected = format!("MG-1101 open [\"operations.runs\",\"operations.steps\"] {RUN}");
    assert_eq!(strings(&mut store, &incidents), [expected]);
    assert!(
        strings(&mut store, &sql!("SELECT cause FROM incidents"))[0].contains("Could not set lock")
    );
    assert_eq!(
        strings(&mut store, &sql!("SELECT status FROM runs")),
        ["succeeded"]
    );
}

/// MG-REQ-0536.3: the rows of a failed test are kept until it passes in its own environment. A
/// contract is not a test, and says nothing of one with its name.
#[test]
fn mg_req_0536_3_failing_rows_are_of_a_test_and_its_environment() {
    let root = temp_root("failing-rows");
    let settings = settings(&root);
    let quality = |kind: &str| {
        let row = json!({"run_id": RUN, "model": "orders", "test": "not_null_id", "kind": kind,
            "status": "passed", "failing_rows": 0, "measured": null, "recorded_at": AT});
        (LineKind::Quality, row)
    };
    let failing = |id: i64| {
        let row =
            json!({"run_id": RUN, "model": "orders", "test": "not_null_id", "row": {"id": id}});
        (LineKind::FailingRow, row)
    };
    let run = |environment: &str, line: (LineKind, Value)| {
        let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
        let mut start = started(RUN, AT);
        start["environment"] = json!(environment);
        journal.append(LineKind::Event, &start).unwrap();
        journal.append(line.0, &line.1).unwrap();
        finalize(&settings, journal, &finished(RUN, AT, 0), clock().now());
        let kept = FILES.list_dir(&settings.failing_rows()).unwrap_or_default();
        kept.len()
    };
    assert_eq!(run("prod", failing(1)), 1);
    assert_eq!(
        run("staging", failing(2)),
        2,
        "each environment has its own"
    );
    assert_eq!(run("prod", quality("contract")), 2);
    assert_eq!(run("staging", quality("test")), 1);
    assert_eq!(run("prod", quality("test")), 0);
}
