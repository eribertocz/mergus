//! MG-REQ-1355.3: an entry of the audit log reads and writes a bounded part of it, and the
//! chain still verifies.

use std::path::Path;

use mergus_ops::{append_audit, audit_log};
use mergus_ports::real::{RealClock, RealDatabase, RealFileSystem};
use mergus_ports::{Clock as _, SqlValue, sql};
use mergus_security::{FIRST_PREVIOUS, link_after, verify_audit};

use crate::audit::{clock, entry};
use crate::common::{self, FILES, database, reopen, settings, strings, table, temp_root};

/// A log of `entries` chained entries, none of them read back.
#[cfg(test)]
fn log(entries: usize) -> String {
    let mut log = String::new();
    let mut last: Option<String> = None;
    for sequence in 1..=entries {
        let previous = last
            .as_ref()
            .map_or_else(|| FIRST_PREVIOUS.to_owned(), |last| link_after(last, 0).1);
        let line = format!(
            "{{\"action\":\"run\",\"environment\":\"prod\",\"exit_code\":0,\
             \"previous\":\"{previous}\",\"run_id\":\"4bf92f3577b34da6a3ce929d0e0e4736\",\
             \"sequence\":{sequence},\"time\":\"2026-11-22T23:15:14.000Z\"}}"
        );
        log.push_str(&line);
        log.push('\n');
        last = Some(line);
    }
    log
}

/// Writes the lines of `text` as the audit log of the project at `root`.
#[cfg(test)]
fn keep(root: &Path, text: &str) {
    let numbers = sql!(
        "INSERT INTO {into} SELECT row_number() OVER (), line \
         FROM unnest(string_split(rtrim(?, chr(10)), chr(10))) AS lines(line)",
        into = common::table("audit_log")
    );
    let written = reopen(root).execute(&numbers, &[SqlValue::Text(text.to_owned())]);
    written.unwrap();
}

/// The next entry follows a log of any size, and SQLite finds its last line by the key, without
/// reading or sorting the others.
#[test]
fn mg_req_1355_work_grows_with_the_change_in_the_audit_log() {
    for entries in [10, 10_000] {
        let root = temp_root("audit-growth");
        let (settings, database) = (settings(&root), database());
        let before = log(entries);
        keep(&root, &before);
        let entry = entry("run", None, None);
        append_audit((&database, &FILES, &clock()), &settings, &entry, None).unwrap();
        let text = audit_log(&database, &FILES, &settings).unwrap();
        assert!(text.starts_with(&before));
        let check = verify_audit(&text);
        assert_eq!((check.entries, check.findings), (entries + 1, Vec::new()));
        let plan = strings(
            &mut reopen(&root),
            &sql!(
                "SELECT detail FROM sqlite_query('operations', 'EXPLAIN QUERY PLAN \
                 SELECT line_number, line FROM audit_log ORDER BY line_number DESC LIMIT 1')"
            ),
        );
        assert!(
            !plan.is_empty() && !plan.concat().contains("TEMP B-TREE"),
            "{plan:?}"
        );
    }
}

/// Lines that are no entries, which only a hand can leave, are kept and still counted.
#[test]
fn mg_req_1355_lines_that_are_no_entries_are_counted() {
    for (before, foreign) in [(0, 1), (3, 1), (3, 60), (60, 3)] {
        let root = temp_root("audit-foreign");
        let (settings, database) = (settings(&root), database());
        let text = log(before) + &"an edited line that is not JSON\n".repeat(foreign);
        keep(&root, &text);
        let entry = entry("run", None, None);
        append_audit((&database, &FILES, &clock()), &settings, &entry, None).unwrap();
        let after = audit_log(&database, &FILES, &settings).unwrap();
        let check = verify_audit(&after);
        assert!(after.starts_with(&text));
        assert_eq!(check.entries, before + foreign + 1);
        // Only the foreign lines are found: the new one follows them.
        let lines: Vec<usize> = check.findings.iter().map(|finding| finding.line).collect();
        let expected: Vec<usize> = (before + 1..=before + foreign).collect();
        assert_eq!(lines, expected);
    }
}

/// MG-REQ-0536.5: writers at once are all kept, in one chain, also when they are the first ones.
#[test]
fn mg_req_0536_writers_at_once_keep_one_chain() {
    let root = temp_root("audit-writers");
    let settings = settings(&root);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let database = database();
                for _ in 0..10 {
                    let ports = (&database as _, &RealFileSystem as _, &RealClock::new() as _);
                    append_audit(ports, &settings, &entry("run", None, None), None).unwrap();
                }
            });
        }
    });
    let text = audit_log(&database(), &FILES, &settings).unwrap();
    let check = verify_audit(&text);
    assert_eq!((check.entries, check.findings), (40, Vec::new()));
}

/// MG-REQ-0536.5: a writer waits for one that is slow to end, as on a disk under load.
#[test]
fn mg_req_0536_5_a_writer_waits_for_a_slow_one() {
    let root = temp_root("audit-slow");
    let settings = settings(&root);
    let log = |database: &RealDatabase| {
        let ports = (database as _, &RealFileSystem as _, &RealClock::new() as _);
        append_audit(ports, &settings, &entry("run", None, None), None)
    };
    log(&database()).unwrap();
    let mut slow = reopen(&root);
    let (writing, written) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let log = &log;
        let other = scope.spawn(move || {
            written.recv().unwrap();
            log(&database())
        });
        let mark = sql!(
            "INSERT INTO {into} VALUES ('slow', '1')",
            into = table("contract")
        );
        slow.transaction(|store| {
            store.execute(&mark, &[])?;
            writing.send(()).unwrap();
            RealClock::new().sleep(std::time::Duration::from_secs(3));
            Ok(())
        })
        .unwrap();
        other.join().unwrap().unwrap();
    });
    let check = verify_audit(&audit_log(&database(), &FILES, &settings).unwrap());
    assert_eq!((check.entries, check.findings), (2, Vec::new()));
}
