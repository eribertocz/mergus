//! MG-REQ-0453.4: what an interrupted file load keeps, and what it reads again, once the files
//! changed meanwhile.

#![cfg(test)]

use std::time::Duration;

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::TimestampMicrosecondType;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{Clock as _, Disk};
use serde_json::json;

use crate::files::world::{World, column, sorted, source, statuses};

/// The `_extracted_at` of each of `rows`, in microseconds.
fn times(rows: &RecordBatch) -> Vec<i64> {
    let at = rows.column_by_name("_extracted_at").unwrap();
    let at = at.as_primitive::<TimestampMicrosecondType>();
    at.values().to_vec()
}

/// A file the load kept that did not change is not read again, and counts its rows.
#[test]
fn mg_req_0453_4_a_kept_file_counts_its_rows() {
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    let mut world = World::new("kept");
    // The load starts long after the files were written, so they are not read again.
    let century = Duration::from_secs(100 * 365 * 86_400);
    world.clock.advance(century);
    world.write("d.csv", b"id,amount\n4,40\n5,50\n");
    world.write("e.csv", b"id,amount\n6,60\n");
    let crash = world.load_with(&RealFileSystem, &orders, Some(1));
    assert!(crash.is_err());
    let started = (world.clock.now().unix_nanos() - 60_000_000_000) / 1_000;
    let started = i64::try_from(started).unwrap();
    assert_eq!(world.store.commits(), 0);
    let resumed = world.load(&orders).unwrap();
    assert!(resumed.resumed);
    assert_eq!(world.work.kept(), 1);
    assert_eq!(world.store.commits(), 1);
    let found = statuses(&world, &resumed.load_id);
    assert_eq!(found, ["d.csv read 2", "e.csv read 1"]);
    assert_eq!(sorted(&world.current(), "amount"), ["40", "50", "60"]);
    // The load is the one that was interrupted, with its time (MG-REQ-0453.4).
    assert_eq!(times(&world.current()), [started; 3]);
}

/// A file read again with no row left gives none of those it had.
#[test]
fn mg_req_0453_4_a_file_emptied_meanwhile_leaves_no_row() {
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    let mut world = World::new("emptied");
    world.write("d.csv", b"id,amount\n4,40\n");
    let crash = world.load_with(&RealFileSystem, &orders, Some(1));
    assert!(crash.is_err());
    world.write("d.csv", b"id,amount\n");
    let resumed = world.load(&orders).unwrap();
    assert!(resumed.resumed);
    assert_eq!(world.current().num_rows(), 0);
    let tables = world.store.tables();
    assert!(
        !tables.contains(&"raw.orders__changes".to_owned()),
        "{tables:?}"
    );
}

/// The columns the path of a file with no row gives reach raw all the same (MG-REQ-0407).
#[test]
fn mg_req_0407_a_file_with_no_row_adds_the_columns_of_its_path() {
    let orders = source(json!({
        "path": "**/*.csv", "format": "csv", "key": "id", "hive_partitioning": true,
    }));
    let mut world = World::new("no-row");
    world.write("a.csv", b"id\n1\n");
    world.load(&orders).unwrap();
    world.write("size=big/b.csv", b"id\n");
    world.load(&orders).unwrap();
    for rows in [world.changes(), world.current()] {
        assert_eq!(column(&rows, "size"), [None]);
    }
}

/// Files of which nothing is kept yet need the room they take; a load that has no room, and one
/// that a person stops, read nothing.
#[test]
fn mg_req_0469_5_files_need_the_room_they_take() {
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    let mut world = World::new("room");
    world.write("d.csv", b"id,amount\n4,40\n");
    let free = |world: &World, free| {
        let disk = Disk {
            free: Some(free),
            ..Disk::default()
        };
        world.work.files.set_disk(std::path::Path::new("/"), disk);
    };
    free(&world, 14);
    world.is_cancelled = true;
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0429"), "{error}");
    assert_eq!(world.store.commits(), 0);
    world.is_cancelled = false;
    world.load(&orders).unwrap_err();
    assert_eq!(world.store.failed_loads(), ["MG-0429"]);
    free(&world, 15);
    world.load(&orders).unwrap();
    // What did not change takes no room.
    free(&world, 0);
    world.touch("d.csv");
    world.load(&orders).unwrap();
}

/// A file that gives a key twice, and rows that cannot be read back, make the next load begin
/// again; a disk that got full does not.
#[test]
fn mg_req_0453_4_only_files_that_serve_are_kept() {
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    let mut world = World::new("spoiled");
    world.write("d.csv", b"id,amount\n4,40\n");
    world.write("e.csv", b"id,amount\n5,50\n5,60\n");
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0504"), "{error}");
    assert!(!world.work.holds_a_load());

    world.write("e.csv", b"id,amount\n5,50\n");
    let crash = world.load_with(&RealFileSystem, &orders, Some(1));
    assert!(crash.is_err());
    world.work.is_full = true;
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0106"), "{error}");
    assert!(world.work.holds_a_load());
    world.work.is_full = false;
    world.work.spoil();
    world.load(&orders).unwrap_err();
    assert!(!world.work.holds_a_load());
    assert!(!world.load(&orders).unwrap().resumed);
    assert_eq!(sorted(&world.current(), "amount"), ["40", "50"]);
}

/// The rows of a file that has none left, in its later version, are deleted (MG-REQ-0457.2).
#[test]
fn mg_req_0457_2_a_file_that_was_emptied_deletes_its_rows() {
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    let mut world = World::new("emptied-later");
    world.write("d.csv", b"id,amount\n4,40\n5,50\n");
    world.load(&orders).unwrap();
    world.write("d.csv", b"id,amount\n");
    world.load(&orders).unwrap();
    assert_eq!(world.current().num_rows(), 0);
    let deleted = sorted(&world.changes(), "_deleted");
    assert_eq!(deleted, ["false", "false", "true", "true"]);
}

/// The rows of a file that changed are replaced, not deleted: without a key nothing says that they
/// are gone, and `vanished = "delete"` is of the files that are.
#[test]
fn mg_req_0457_2_a_changed_file_without_a_key_deletes_nothing() {
    let options = json!({ "path": "*.csv", "format": "csv", "vanished": "delete" });
    let orders = source(options);
    let mut world = World::new("changed-keyless");
    world.write("d.csv", b"id,amount\n4,40\n");
    world.load(&orders).unwrap();
    world.write("d.csv", b"id,amount\n4,41\n5,50\n");
    world.load(&orders).unwrap();
    assert_eq!(sorted(&world.current(), "amount"), ["41", "50"]);
    let deleted = sorted(&world.changes(), "_deleted");
    assert!(
        deleted.iter().all(|deleted| deleted == "false"),
        "{deleted:?}"
    );
}
