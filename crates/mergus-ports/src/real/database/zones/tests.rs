//! Tests of the zone of every connection and of the exact append of zoned columns.

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, TimestampNanosecondArray};
use arrow::record_batch::RecordBatch;

use crate::real::RealDatabase;
use crate::{Database, DatabaseConnection, DatabaseLocation, SessionLock, SqlValue};

/// The text of the one value of `sql`.
fn text(connection: &mut dyn DatabaseConnection, sql: &str) -> String {
    let batches = connection.query_arrow(sql, &[]).unwrap();
    batches[0].column(0).as_string::<i32>().value(0).to_owned()
}

/// MG-REQ-0605: `icu` is in the binary, and every kind of connection is in UTC.
#[test]
fn mg_req_0605_every_connection_is_in_utc() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let file = dir.join("a.duckdb");
    drop(
        database
            .connect(&DatabaseLocation::File(file.clone()))
            .unwrap(),
    );
    // One after the other: on Windows two connections cannot hold one file.
    let open: [&dyn Fn() -> Box<dyn DatabaseConnection>; 4] = [
        &|| database.connect(&DatabaseLocation::InMemory).unwrap(),
        &|| {
            database
                .connect(&DatabaseLocation::File(file.clone()))
                .unwrap()
        },
        &|| {
            database
                .connect(&DatabaseLocation::ReadOnly(file.clone()))
                .unwrap()
        },
        &|| database.connect_files(&dir).unwrap(),
    ];
    for connect in open {
        let mut connection = connect();
        let connection = connection.as_mut();
        let zone = text(connection, "SELECT current_setting('TimeZone')");
        assert_eq!(zone, "UTC");
        let calendar = text(connection, "SELECT current_setting('Calendar')");
        assert_eq!(calendar, "gregorian");
        let collation = text(connection, "SELECT current_setting('default_collation')");
        assert_eq!(collation, "");
        // Madrid is one hour ahead of UTC in winter and two in summer.
        let sql = "SELECT (TIMESTAMPTZ '2026-07-01 23:30:00+02' AT TIME ZONE 'Europe/Madrid') \
                   || '|' || date_trunc('day', TIMESTAMPTZ '2026-07-02 01:30:00+02')";
        let expected = "2026-07-01 23:30:00|2026-07-01 00:00:00+00";
        assert_eq!(text(connection, sql), expected);
    }
}

/// The text of a project cannot change the zone: neither a step, in a locked session, nor a
/// macro file.
#[test]
fn mg_req_0605_a_locked_session_stays_in_utc() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection.lock(&SessionLock::default()).unwrap();
    for sql in [
        "SET TimeZone = 'Asia/Tokyo'",
        "SET SESSION TimeZone = 'Asia/Tokyo'",
        "SET GLOBAL TimeZone = 'Asia/Tokyo'",
        "PRAGMA TimeZone = 'Asia/Tokyo'",
        "RESET TimeZone",
        "SET Calendar = 'buddhist'",
        "SET default_collation = 'de'",
    ] {
        assert!(connection.execute(sql, &[]).is_err(), "{sql}");
        let run = database.run_macros(sql).unwrap();
        assert!(run.refused.is_some(), "{sql}");
    }
    let zone = text(connection.as_mut(), "SELECT current_setting('TimeZone')");
    assert_eq!(zone, "UTC");
}

/// MG-REQ-0604.1: an instant keeps its nanoseconds on its way into a table.
#[test]
fn mg_req_0604_1_an_appended_instant_keeps_its_nanoseconds() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection
        .execute("CREATE TABLE t (a TIMESTAMPTZ_NS, n TIMESTAMP_NS)", &[])
        .unwrap();
    let values = vec![Some(1_764_201_600_000_000_001), None, Some(-1)];
    let zoned: ArrayRef =
        Arc::new(TimestampNanosecondArray::from(values.clone()).with_timezone("Europe/Madrid"));
    let naive: ArrayRef = Arc::new(TimestampNanosecondArray::from(values.clone()));
    let batch = RecordBatch::try_from_iter([("a", zoned), ("n", naive)]).unwrap();
    connection.append_arrow("t", &batch).unwrap();
    let sql = "SELECT epoch_ns(a), epoch_ns(n) FROM t WHERE ? ORDER BY rowid";
    let batches = connection
        .query_arrow(sql, &[SqlValue::Boolean(true)])
        .unwrap();
    for column in batches[0].columns() {
        let found = column.as_primitive::<arrow::datatypes::Int64Type>();
        assert_eq!(found.iter().collect::<Vec<_>>(), values);
    }
}

/// A new, empty directory of one test.
fn scratch() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mergus-zones-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
