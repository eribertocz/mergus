//! MG-REQ-1541.4, MG-REQ-0536.4: operations carries its state version in a row of `contract`; one
//! of another version is kept beside a new one, whose audit log follows it.

#![cfg(test)]

use crate::audit::entry;
use crate::common;

use common::{FILES, clock, database, file, reopen, settings, strings, temp_root};
use mergus_ops::{OpsStore, append_audit, audit_log};
use mergus_ports::{FileSystem, SqlText, sql};
use mergus_security::{line_hash, verify_audit};
use serde_json::{Value, json};

// size: one table: each version found, what is made, and what is kept apart
/// MG-REQ-0536.4: whoever deleted what can still be read, and the new log begins with the hash of
/// the last line of the former one. Reading leaves everything as it is.
#[test]
fn mg_req_0536_operations_of_another_state_version_is_kept_apart() {
    let contract = || common::table("contract");
    let changes: [(u32, SqlText); 3] = [
        (
            0,
            sql!(
                "DELETE FROM {into} WHERE contract = 'state_version'",
                into = contract()
            ),
        ),
        (
            1,
            sql!(
                "UPDATE {into} SET version = '1' WHERE contract = 'state_version'",
                into = contract()
            ),
        ),
        (
            3,
            sql!(
                "UPDATE {into} SET version = '3' WHERE contract = 'state_version'",
                into = contract()
            ),
        ),
    ];
    for (version, change) in changes {
        let root = temp_root("other-version");
        let (settings, database) = (settings(&root), database(&root));
        let append = |action| {
            let entry = entry(action, None, None);
            append_audit((&database, &FILES, &clock()), &settings, &entry, None).unwrap();
        };
        append("run");
        let former = audit_log(&database, &FILES, &settings).unwrap();
        reopen(&root).execute(&change, &[]).unwrap();
        let read = OpsStore::read(&database, &FILES, &settings).unwrap();
        assert!(read.is_none(), "{version}: its history is not read");
        let kept = file(&settings).with_file_name(format!("operations.before-{version}.sqlite"));
        assert!(!FILES.exists(&kept).unwrap(), "reading moves nothing");

        append("backfill");
        assert!(FILES.exists(&kept).unwrap(), "{version}");
        let text = audit_log(&database, &FILES, &settings).unwrap();
        let first: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(first["action"], "operations_replaced");
        assert_eq!(first["former_state_version"], json!(version));
        let last = former.lines().last().unwrap();
        assert_eq!(first["former_last_line"], line_hash(last).as_str());
        let check = verify_audit(&text);
        assert_eq!((check.entries, check.findings), (2, Vec::new()));
    }
}

/// A second one of the same version does not take the place of the first.
#[test]
fn mg_req_0536_a_former_operations_is_never_replaced() {
    let root = temp_root("other-version-twice");
    for _ in 0..2 {
        let older = sql!(
            "UPDATE {into} SET version = '1' WHERE contract = 'state_version'",
            into = common::table("contract")
        );
        reopen(&root).execute(&older, &[]).unwrap();
    }
    drop(reopen(&root));
    let folder = root.join("mergus/operations");
    for name in ["operations.before-1.sqlite", "operations.before-1-2.sqlite"] {
        assert!(FILES.exists(&folder.join(name)).unwrap(), "{name}");
    }
}

/// MG-REQ-1541.4: a creation cut short before its rows is taken up again.
#[test]
fn mg_req_1541_operations_that_holds_nothing_yet_is_made() {
    let root = temp_root("empty");
    let clear = sql!("DELETE FROM {into}", into = common::table("contract"));
    reopen(&root).execute(&clear, &[]).unwrap();
    let read = OpsStore::read(&database(&root), &FILES, &settings(&root)).unwrap();
    assert!(read.is_none());
    let count = sql!("SELECT count(*) FROM contract");
    assert_eq!(strings(&mut reopen(&root), &count), ["2"]);
}
