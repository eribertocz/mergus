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

/// MG-REQ-0469: the mark that takes the place of the one of a failure goes after the marks kept
/// before it, in the same commit; a load that fails takes it back.
#[test]
fn mg_req_0469_a_mark_takes_the_place_of_another_in_the_next_commit() {
    let (store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    let mark = |id: &str| stream(rows(&[("erp", "orders", id)]));
    let key = ["id".to_owned()];
    let replace = |ops: &mut Deferred<'_>, id: &str| {
        let data = mark(id);
        ops.write_rows("loads", Some(&version), &key, mark("2"), data)
            .unwrap();
    };
    replace(&mut ops, "8");
    assert!(ops.waits());
    ops.discard().unwrap();
    assert!(!ops.waits());

    ops.write("loads", WriteMode::Append, mark("6")).unwrap();
    replace(&mut ops, "9");
    // Nothing of them is in the store until the commit.
    assert_eq!(store.state().commits, [0; 0]);
    let after = ops.commit().unwrap();
    assert_eq!(store.state().commits.len(), 1);
    let written: Vec<String> = ops
        .take_committed()
        .into_iter()
        .flat_map(|(table, batch)| {
            assert_eq!(table, "loads");
            ids(stream(batch))
        })
        .collect();
    assert_eq!(written, ["6", "9"]);
    let orders = about("erp", "orders");
    let found = ids(ops.read_rows_at("loads", &after, &orders).unwrap());
    // This store replaces the whole table: what it holds after says that the mark went last.
    assert_eq!(found.last().map(String::as_str), Some("9"));
}
