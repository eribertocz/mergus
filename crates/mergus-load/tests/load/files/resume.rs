//! MG-REQ-0453.4: what an interrupted file load keeps, and what it reads again, once the files
//! changed meanwhile.

#![cfg(test)]

use std::time::Duration;

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::TimestampMicrosecondType;
use mergus_ports::Clock as _;
use mergus_ports::real::RealFileSystem;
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
