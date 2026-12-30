//! What a deferred store takes back when a load fails (MG-REQ-0542.1).

use mergus_adapter::{Deferred, StorageAdapter as _, WriteMode};

use super::{about, filled, held, ids, rows, stream};

/// MG-REQ-0542.1: a load that failed takes back what it had written, its marks too; the marks of
/// the loads before it stay.
#[test]
fn mg_req_0542_1_a_load_that_failed_takes_its_marks_back() {
    let (store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    let mark = |id: &str| stream(rows(&[("erp", "orders", id)]));
    ops.write("loads", WriteMode::Append, mark("6")).unwrap();
    assert_eq!(ops.commit().unwrap(), version);
    ops.write("loads", WriteMode::Append, mark("7")).unwrap();
    ops.write("raw.orders", WriteMode::Replace, mark("8"))
        .unwrap();
    assert!(!store.state().staged.is_empty());
    ops.discard().unwrap();
    assert!(store.state().staged.is_empty());
    ops.flush().unwrap();
    let version = ops.version().unwrap();
    let orders = about("erp", "orders");
    let found = ops.read_rows_at("loads", &version, &orders).unwrap();
    assert_eq!(ids(found), ["2", "6"]);
    assert!(ops.read_at("raw.orders", &version).is_err());
}

/// MG-REQ-0711.1: rows that replace others are in the commit of their load, not in a later one.
#[test]
fn mg_req_0711_1_rows_replaced_are_committed_at_once() {
    let (store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    let [replaced, data] = ["8", "9"].map(|id| stream(rows(&[("erp", "orders", id)])));
    let key = ["id".to_owned()];
    ops.write_rows("raw.orders", Some(&version), &key, replaced, data)
        .unwrap();
    let after = ops.commit().unwrap();
    assert_ne!(after, version);
    assert_eq!(ids(ops.read_at("raw.orders", &after).unwrap()), ["9"]);
}
