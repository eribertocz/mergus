//! What a process that watches a project sees of its runs (MG-REQ-1432.1).

#![cfg(test)]

use std::path::Path;

use crate::common::{
    FILES, RUN, clock, database, file, finalize, finished, settings, started, step, temp_root,
};
use mergus_ops::tables::JOURNAL;
use mergus_ops::{
    AuditEntry, Follower, Journal, LineKind, OpsStore, Watched, append_audit, clean,
    incident_states, load_incident,
};
use mergus_ports::{Clock as _, FileSystem as _, sql};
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
        accepted: &std::collections::BTreeMap::new(),
        time: clock().now(),
        action: "run",
        run_id: run,
        environment: "prod",
        actor: None,
        host: None,
        exit_code: 0,
        without: None,
    };
    append_audit(
        (&database(), &FILES, &clock()),
        &settings(root),
        &entry,
        None,
    )
    .unwrap();
}

#[test]
fn mg_req_1432_1_the_events_of_every_run_are_followed() {
    let root = temp_root("follow");
    let (settings, database) = (settings(&root), database());
    let mut before = Journal::create(&FILES, &settings, OTHER, None).unwrap();
    before.append(LineKind::Event, &started(OTHER, AT)).unwrap();
    let mut follower = Follower::new(&FILES, Some(&database), settings.clone());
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
    let (settings, database) = (settings(&root), database());
    let journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    let mut follower = Follower::new(&FILES, Some(&database), settings.clone());
    clean(&FILES, &settings, &journal.close(), &[]);
    assert!(!follower.look().missed);
    audited(&root, RUN);
    assert!(!follower.look().missed);
}

/// A line that is not whole yet is told when it is.
#[test]
fn mg_req_1432_1_half_a_line_is_not_an_event() {
    let root = temp_root("follow-half");
    let (settings, database) = (settings(&root), database());
    let mut follower = Follower::new(&FILES, Some(&database), settings.clone());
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
    let database = database();
    let mut watched = Watched::new(&FILES, Some(&database), &settings);
    assert_eq!(watched.changed(incident_states), None);
    assert!(!FILES.exists(file(&settings)).unwrap(), "it is not made");
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
    let incident = load_incident(RUN, "why", &["runs".to_owned()], AT);
    journal.append(LineKind::Incident, &incident).unwrap();
    finalize(&settings, journal, &finished(RUN, AT, 0), clock().now());
    let states = watched.changed(incident_states).unwrap();
    let id = incident["incident_id"].as_str().unwrap();
    assert_eq!(states.get(id).map(String::as_str), Some("open"));
    assert_eq!(states.len(), 1);
    assert_eq!(watched.changed(incident_states), None, "nothing changed");
}

/// MG-REQ-1432.1: what a command that is still open wrote is only in the log of the database, and
/// it is seen all the same.
#[test]
fn mg_req_1432_1_what_an_open_command_wrote_is_seen() {
    let root = temp_root("follow-log");
    let (settings, database) = (settings(&root), database());
    let mut open = OpsStore::open(&database, &FILES, &settings, &clock()).unwrap();
    let mut watched = Watched::new(&FILES, Some(&database), &settings);
    let journal = open.table(&JOURNAL);
    // While somebody reads, SQLite leaves what is written in its log.
    let mut reading = OpsStore::read(&database, &FILES, &settings)
        .unwrap()
        .unwrap();
    reading.execute(&sql!("BEGIN"), &[]).unwrap();
    let count = sql!("SELECT count(*) FROM {journal}", journal);
    reading.query(&count, &[]).unwrap();
    for line in 1..=3 {
        let row = sql!(
            "INSERT INTO {journal} SELECT 'r' || count(*), count(*), '{{}}' FROM {journal}",
            journal
        );
        open.execute(&row, &[]).unwrap();
        let read =
            |store: &mut OpsStore| store.query(&sql!("SELECT * FROM {journal}", journal), &[]);
        let found = watched.changed(read).unwrap();
        let rows: usize = found.iter().map(|batch| batch.num_rows()).sum();
        assert_eq!(rows, line);
        assert!(watched.changed(read).is_none(), "{line}");
    }
}
