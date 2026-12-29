//! MG-REQ-1541.4, MG-REQ-1546.2: the ops database carries its state version in a row of
//! `ops.contract`; one of another version is refused and left as it is.

#![cfg(test)]

use crate::common;

use common::{FILES, database, settings, temp_root};
use mergus_ops::{OpsError, OpsStore, ops_state};
use mergus_ports::{FileSystem, SqlText, sql};

/// A database whose `ops.contract` was changed by `sql`: the state version read, and the error
/// of its opening, which changes no byte of it.
fn refused(name: &str, sql: &SqlText) -> (Option<u32>, OpsError) {
    let root = temp_root(name);
    let settings = settings(&root);
    let mut store = OpsStore::open(&database(&root), &FILES, &settings).unwrap();
    for statement in [sql, &sql!("CHECKPOINT")] {
        store.connection().execute(statement, &[]).unwrap();
    }
    drop(store);
    let before = FILES.read(&settings.database()).unwrap();
    let found = ops_state(&database(&root), &FILES, &settings).unwrap();
    let error = OpsStore::open(&database(&root), &FILES, &settings)
        .err()
        .unwrap();
    assert_eq!(FILES.read(&settings.database()).unwrap(), before);
    (found, error)
}

#[test]
fn mg_req_1541_ops_database_of_another_state_version_is_refused_untouched() {
    for (name, sql, version, code, said) in [
        (
            "unmarked",
            sql!("DELETE FROM contract WHERE contract = 'state_version'"),
            0,
            "MG-1504",
            "older than the state version 2",
        ),
        (
            "older",
            sql!("UPDATE contract SET version = '1' WHERE contract = 'state_version'"),
            1,
            "MG-1504",
            "older than the state version 2",
        ),
        (
            "newer",
            sql!("UPDATE contract SET version = '3' WHERE contract = 'state_version'"),
            3,
            "MG-1501",
            "newer than the state version 2 of this binary; use a newer binary",
        ),
    ] {
        let (found, error) = refused(name, &sql);
        assert_eq!(found, Some(version), "{name}");
        assert_eq!(error.code(), Some(code), "{error}");
        let told = error.to_string();
        assert!(
            told.contains(&format!("version {version}, {said}"))
                && told.ends_with("No table of the store is touched"),
            "{told}"
        );
    }
}

#[test]
fn mg_req_1541_ops_database_that_holds_nothing_yet_is_created() {
    let root = temp_root("empty");
    let settings = settings(&root);
    let found = || ops_state(&database(&root), &FILES, &settings).unwrap();
    assert_eq!(found(), None);
    let mut store = OpsStore::open(&database(&root), &FILES, &settings).unwrap();
    store
        .connection()
        .execute(&sql!("DELETE FROM contract"), &[])
        .unwrap();
    drop(store);
    // A creation cut short before its rows is taken up again.
    assert_eq!(found(), None);
    drop(OpsStore::open(&database(&root), &FILES, &settings).unwrap());
    assert_eq!(found(), Some(2));
}
