//! What a process that watches a project sees of its runs (MG-REQ-1432.1), and a run that ends
//! while it looks (MG-REQ-1430.3).

#![cfg(test)]

use std::path::Path;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use crate::common::{
    FILES, RUN, clock, database, finalize, finished, settings, started, step, temp_root,
};
use mergus_ops::{
    AuditEntry, Follower, Journal, LineKind, append_audit, clean, incident_states, load_incident,
};
use mergus_ops::{OpsStore, Waiting};
use mergus_ports::real::RealClock;
use mergus_ports::{
    Clock as _, Database, DatabaseConnection, DatabaseLocation, FileSystem as _, Operation, Place,
    PortError, PortName, Timestamp,
};
use serde_json::Value;

const AT: &str = "2026-11-22T23:15:14.000Z";
const OTHER: &str = "00f067aa0ba902b700f067aa0ba902b7";

/// The type of each event, with its run.
fn told(events: &[Value]) -> Vec<(&str, &str)> {
    let text = |event: &'_ Value, key: &str| event[key].as_str().unwrap().to_owned();
    events
        .iter()
        .map(|event| {
            let run = if text(event, "run_id") == RUN {
                "run"
            } else {
                "other"
            };
            (run, event["type"].as_str().unwrap())
        })
        .collect()
}

/// Appends the audit entry of `run`.
fn audited(root: &Path, run: &str) {
    let entry = AuditEntry {
        time: clock().now(),
        action: "run",
        run_id: run,
        environment: "prod",
        actor: None,
        host: None,
        exit_code: 0,
    };
    append_audit(&FILES, &settings(root), &entry, None, &clock()).unwrap();
}

#[test]
fn mg_req_1432_1_the_events_of_every_run_are_followed() {
    let root = temp_root("follow");
    let settings = settings(&root);
    let mut before = Journal::create(&FILES, &settings, OTHER, None).unwrap();
    before.append(LineKind::Event, &started(OTHER, AT)).unwrap();
    let mut follower = Follower::new(&FILES, settings.clone());
    assert!(
        follower.look().events.is_empty(),
        "what was before is not told"
    );

    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    journal
        .append(LineKind::Step, &step(RUN, "orders", 2, AT))
        .unwrap();
    let seen = follower.look();
    assert_eq!(told(&seen.events), [("run", "run_started")]);
    assert!(follower.look().events.is_empty(), "each is told once");

    // The rest of one run, and the end of another whose journal is deleted before the look.
    before
        .append(LineKind::Event, &finished(OTHER, AT, 0))
        .unwrap();
    audited(&root, OTHER);
    clean(&FILES, &settings, &before.close(), &[]);
    let seen = follower.look();
    if cfg!(unix) {
        assert_eq!(told(&seen.events), [("other", "run_finished")]);
    }
    assert!(!seen.missed);

    // One that started and ended between two looks.
    audited(&root, "11111111111111111111111111111111");
    assert!(follower.look().missed);
    assert!(!follower.look().missed);
}

/// One whose journal was deleted while the follower looked: its entry comes at the next look.
#[test]
fn mg_req_1432_1_a_run_that_ended_was_seen() {
    let root = temp_root("follow-ended");
    let settings = settings(&root);
    let journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    let mut follower = Follower::new(&FILES, settings.clone());
    clean(&FILES, &settings, &journal.close(), &[]);
    assert!(!follower.look().missed);
    audited(&root, RUN);
    assert!(!follower.look().missed);
}

/// A line that is not whole yet is told when it is.
#[test]
fn mg_req_1432_1_half_a_line_is_not_an_event() {
    let root = temp_root("follow-half");
    let settings = settings(&root);
    let mut follower = Follower::new(&FILES, settings.clone());
    let path = settings.journal(RUN);
    FILES.create_dir_all(path.parent().unwrap()).unwrap();
    let line = format!("{{\"kind\":\"event\",\"data\":{}}}\n", started(RUN, AT));
    let (start, rest) = line.split_at(40);
    let mut file = FILES.create(&path).unwrap();
    file.write_all(start.as_bytes()).unwrap();
    file.flush().unwrap();
    assert!(follower.look().events.is_empty());
    file.write_all(rest.as_bytes()).unwrap();
    file.flush().unwrap();
    assert_eq!(told(&follower.look().events), [("run", "run_started")]);
}

#[test]
fn mg_req_1432_1_the_state_of_each_incident() {
    let root = temp_root("follow-incidents");
    let settings = settings(&root);
    let database = database(&root);
    assert!(incident_states(&database, &settings).unwrap().is_empty());
    assert!(
        !FILES.exists(&settings.database()).unwrap(),
        "it is not made"
    );
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    let incident = load_incident(RUN, "why", &["ops.runs".to_owned()], AT);
    journal.append(LineKind::Incident, &incident).unwrap();
    finalize(
        &root,
        &settings,
        journal,
        &finished(RUN, AT, 0),
        clock().now(),
    );
    let states = incident_states(&database, &settings).unwrap();
    let id = incident["incident_id"].as_str().unwrap();
    assert_eq!(states.get(id).map(String::as_str), Some("open"));
    assert_eq!(states.len(), 1);
}

/// A database that another process holds for the first `Duration`, and how often it was asked.
struct Held<'a> {
    inner: &'a dyn Database,
    clock: &'a mergus_sim::SimClock,
    until: Timestamp,
    asked: Mutex<u32>,
    error: Failing,
}

/// The error of what is held.
type Failing = fn(Place) -> PortError;

impl Database for Held<'_> {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        *self.asked.lock().unwrap() += 1;
        if self.clock.now() < self.until {
            let place = Place::new(PortName::Database, Operation::Open, "ops.duckdb");
            return Err((self.error)(place));
        }
        self.inner.connect(location)
    }
}

#[test]
fn mg_req_1430_3_a_busy_ops_database_is_waited_for() {
    let root = temp_root("waiting");
    let database = database(&root);
    // The seconds it is held, and those it is waited for: ten at most.
    let cases: [(u64, Failing, u64, bool); 4] = [
        (
            3,
            |place| PortError::Conflict(format!("{place:?}")),
            3,
            true,
        ),
        (3, |place| place.failed("Could not set lock"), 3, true),
        (
            30,
            |place| PortError::Conflict(format!("{place:?}")),
            10,
            false,
        ),
        // Waiting would not make a file.
        (3, PortError::NotFound, 0, false),
    ];
    for (seconds, error, waits, opens) in cases {
        let clock = clock();
        let start = clock.now();
        let until = start.unix_nanos() + i128::from(seconds) * 1_000_000_000;
        let held = Held {
            inner: &database,
            clock: &clock,
            until: Timestamp::from_unix_nanos(until),
            asked: Mutex::new(0),
            error,
        };
        let waiting = Waiting::new(&held, &clock);
        assert_eq!(
            OpsStore::open(&waiting, &FILES, &settings(&root)).is_ok(),
            opens
        );
        let waited = clock.now().unix_nanos() - start.unix_nanos();
        assert_eq!(waited, i128::from(waits) * 1_000_000_000);
        assert_eq!(*held.asked.lock().unwrap() > 1, waited > 0);
    }
}

/// Two connections of one process share the file, so a second database, of another process, is
/// what a run meets: here both are real, and the reader lets go after a moment.
#[test]
fn mg_req_1430_3_the_end_of_a_reader_lets_the_writer_in() {
    let root = temp_root("waiting-real");
    let database = database(&root);
    let settings = settings(&root);
    drop(OpsStore::open(&database, &FILES, &settings).unwrap());
    let reader = database
        .connect(&DatabaseLocation::ReadOnly(settings.database()))
        .unwrap();
    let clock = RealClock::new();
    thread::scope(|scope| {
        scope.spawn(|| {
            clock.sleep(Duration::from_millis(600));
            drop(reader);
        });
        let waiting = Waiting::new(&database, &clock);
        assert!(OpsStore::open(&waiting, &FILES, &settings).is_ok());
    });
}
