//! MG-REQ-0718.2 on the simulated `Database`: the size of the files of a table at a version,
//! read from the DuckLake metadata, never from the data.

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch};
use mergus_adapter::{AdapterError, FileSizes, VersionRef};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::{DuckLakeCatalog, SqlValue, Timestamp};
use mergus_sim::{ClockFaults, DatabaseFaults, SimClock, SimDatabase};

const SNAPSHOT_EXISTS: &str =
    "SELECT count(*) AS found FROM ducklake_snapshots(?) WHERE snapshot_id = ?";
const TABLE_EXISTS: &str = "SELECT count(*) AS found \
                            FROM \"__ducklake_metadata_lake\".\"main\".ducklake_table AS t \
                            JOIN \"__ducklake_metadata_lake\".\"main\".ducklake_schema AS s \
                            ON s.schema_id = t.schema_id \
                            WHERE s.schema_name = ? AND t.table_name = ? \
                            AND t.begin_snapshot <= ? \
                            AND (t.end_snapshot IS NULL OR t.end_snapshot > ?)";
const FILE_BYTES: &str = "SELECT CAST(coalesce(sum(data_file_size_bytes), 0) \
                          + coalesce(sum(delete_file_size_bytes), 0) AS BIGINT) AS bytes \
                          FROM ducklake_list_files(?, ?, snapshot_version => ?, schema => ?)";

#[cfg(test)]
fn open(database: &SimDatabase) -> DuckLakeAdapter {
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: "metadata.ducklake".to_owned(),
        data_path: "data/".to_owned(),
        encrypted: false,
        writer: None,
    };
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    DuckLakeAdapter::open(database, &catalog, Arc::new(clock)).unwrap()
}

#[cfg(test)]
fn text(value: &str) -> SqlValue {
    SqlValue::Text(value.to_owned())
}

#[cfg(test)]
fn one(name: &str, value: i64) -> Vec<RecordBatch> {
    let column: ArrayRef = Arc::new(Int64Array::from(vec![value]));
    vec![RecordBatch::try_from_iter([(name, column)]).unwrap()]
}

#[cfg(test)]
fn record_snapshot(database: &SimDatabase, id: i64, found: i64) {
    let params = vec![text("lake"), SqlValue::Integer(id)];
    database.record_query(SNAPSHOT_EXISTS, params, one("found", found));
}

#[test]
fn mg_req_0718_file_bytes_sums_the_files_of_the_table_at_the_version() {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    record_snapshot(&database, 3, 1);
    let table = vec![
        text("main"),
        text("orders"),
        SqlValue::Integer(3),
        SqlValue::Integer(3),
    ];
    database.record_query(TABLE_EXISTS, table, one("found", 1));
    let files = vec![
        text("lake"),
        text("orders"),
        SqlValue::Integer(3),
        text("main"),
    ];
    database.record_query(FILE_BYTES, files, one("bytes", 4096));
    let adapter = open(&database);
    let bytes = adapter.file_bytes("orders", &VersionRef::new("3")).unwrap();
    assert_eq!(bytes, 4096);
    // Only the metadata is read: no query touches the table itself.
    assert!(
        database
            .queried()
            .iter()
            .all(|(sql, _)| !sql.contains("\"orders\"")),
        "{:?}",
        database.queried()
    );
}

#[test]
fn mg_req_0718_file_bytes_of_a_table_not_in_the_catalog_is_zero() {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    record_snapshot(&database, 3, 1);
    let table = vec![
        text("main"),
        text("orders"),
        SqlValue::Integer(3),
        SqlValue::Integer(3),
    ];
    database.record_query(TABLE_EXISTS, table, one("found", 0));
    let adapter = open(&database);
    let bytes = adapter.file_bytes("orders", &VersionRef::new("3")).unwrap();
    assert_eq!(bytes, 0);
}

#[test]
fn mg_req_0718_file_bytes_at_an_unknown_version_fails_typed() {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    record_snapshot(&database, 9, 0);
    let adapter = open(&database);
    for version in ["9", "not a snapshot"] {
        let error = adapter
            .file_bytes("orders", &VersionRef::new(version))
            .unwrap_err();
        let AdapterError::VersionUnavailable { table, version: at } = error else {
            panic!("not a `VersionUnavailable` error: {error}");
        };
        assert_eq!((table.as_str(), at.as_str()), ("orders", version));
    }
}
