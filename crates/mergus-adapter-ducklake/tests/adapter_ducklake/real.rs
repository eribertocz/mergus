//! MG-REQ-0286, MG-REQ-0288 and MG-REQ-0718.2 on a real DuckLake catalog. The real `Database` installs the
//! signed `ducklake` extension into the user cache the first time; the test returns at once
//! when the extension is not cached and cannot be downloaded.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, FileSizes, Retention, StorageAdapter, VersionRef, WriteMode,
};
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeError, file_bytes, latest_snapshot};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem,
    PortError, sql,
};

/// Opens the adapter on `catalog` with the real `Database`, which installs `ducklake` into
/// the user cache the first time (MG-REQ-0194). Returns `None` when the extension is not
/// cached and cannot be downloaded, except in CI (`CI` set), where that fails the test so
/// that a green CI proves the DuckLake SQL ran.
#[cfg(test)]
pub fn open(catalog: &DuckLakeCatalog) -> Option<DuckLakeAdapter> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return None;
    };
    let database = RealDatabase::new(&cache_dir);
    match DuckLakeAdapter::open(&database, catalog, Arc::new(RealClock::new())) {
        Ok(adapter) => Some(adapter),
        Err(AdapterError::Storage(error))
            if matches!(
                error.downcast_ref::<DuckLakeError>(),
                Some(DuckLakeError::Port(PortError::ExtensionUnavailable { .. }))
            ) =>
        {
            assert!(
                !in_ci,
                "the `ducklake` extension is unavailable in CI: {error}"
            );
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// Returns a new, empty directory under the target directory of the tests.
#[cfg(test)]
pub fn scratch() -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-ducklake")
}

#[cfg(test)]
fn orders(ids: Vec<i64>) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
    let column: ArrayRef = Arc::new(Int64Array::from(ids));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![column]);
    Box::new(RecordBatchIterator::new([batch], schema))
}

#[cfg(test)]
fn ids(adapter: &DuckLakeAdapter, version: &VersionRef) -> Vec<i64> {
    let mut ids: Vec<i64> = adapter
        .read_at("orders", version)
        .unwrap()
        .flat_map(|batch| {
            let batch = batch.unwrap();
            batch
                .column(0)
                .as_primitive::<Int64Type>()
                .values()
                .to_vec()
        })
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn ducklake_round_trip_keeps_uncommitted_rows_and_live_versions() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    adapter
        .write("orders", WriteMode::Append, orders(vec![1, 2]))
        .unwrap();
    let first = adapter.commit().unwrap();

    // MG-REQ-0286: rows written and not committed are not in the published version.
    adapter
        .write("orders", WriteMode::Append, orders(vec![3]))
        .unwrap();
    assert_eq!(ids(&adapter, &first), [1, 2]);
    let second = adapter.commit().unwrap();
    assert_eq!(ids(&adapter, &second), [1, 2, 3]);
    adapter
        .write("orders", WriteMode::Replace, orders(vec![4]))
        .unwrap();
    let third = adapter.commit().unwrap();
    assert_eq!(ids(&adapter, &third), [4]);

    // MG-REQ-0288: a live version survives; an unreferenced old one is expired.
    let retention = Retention {
        live: vec![first.clone()],
        rollback_window: Duration::ZERO,
    };
    adapter.expire(&retention).unwrap();
    assert_eq!(ids(&adapter, &first), [1, 2]);
    assert_eq!(ids(&adapter, &third), [4]);
    let error = adapter.read_at("orders", &second).err().unwrap();
    assert!(
        matches!(error, AdapterError::VersionUnavailable { .. }),
        "{error}"
    );
}

#[test]
fn mg_req_0718_file_bytes_are_the_sizes_of_the_files_on_disk() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    // Enough rows that DuckLake writes a Parquet file rather than inlining them.
    adapter
        .write("orders", WriteMode::Append, orders((0..100_000).collect()))
        .unwrap();
    let version = adapter.commit().unwrap();
    let on_disk = bytes_under(&dir.join("data"));
    assert!(on_disk > 0);
    assert_eq!(adapter.file_bytes("orders", &version).unwrap(), on_disk);
    assert_eq!(adapter.file_bytes("customers", &version).unwrap(), 0);
}

/// The bytes of every file under `path`, at any depth, read through the file system port.
#[cfg(test)]
fn bytes_under(path: &std::path::Path) -> u64 {
    match RealFileSystem.list_dir(path) {
        Ok(entries) => entries.iter().map(|entry| bytes_under(entry)).sum(),
        Err(_) => u64::try_from(RealFileSystem.read(path).unwrap().len()).unwrap(),
    }
}

/// A session of the real `Database` with `catalog` attached, the adapter's closed first.
#[cfg(test)]
fn session(catalog: &DuckLakeCatalog) -> Box<dyn DatabaseConnection> {
    let cache_dir = RealEnvironment.cache_dir().unwrap();
    let mut session = RealDatabase::new(&cache_dir)
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    session
        .attach_ducklake(catalog, &mergus_ports::DuckLakeAccess::default())
        .unwrap();
    session
}

#[test]
fn mg_req_0718_delete_files_count_in_bytes_scanned() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    adapter
        .write("orders", WriteMode::Append, orders((0..100_000).collect()))
        .unwrap();
    let written = adapter.commit().unwrap();
    let data_only = adapter.file_bytes("orders", &written).unwrap();
    drop(adapter);
    // A delete of some rows of a Parquet file writes a delete file beside it.
    let mut session = session(&catalog);
    session
        .execute(&sql!("DELETE FROM lake.orders WHERE id % 7 = 0"), &[])
        .unwrap();
    let deleted = latest_snapshot(session.as_mut(), "lake").unwrap().unwrap();
    let bytes = file_bytes(session.as_mut(), &catalog, "orders", deleted).unwrap();
    assert!(bytes > data_only, "{bytes} <= {data_only}");
    assert_eq!(bytes, bytes_under(&dir.join("data")));
}

#[test]
fn mg_req_0718_table_existence_is_read_at_the_snapshot() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    adapter
        .write("orders", WriteMode::Append, orders((0..100_000).collect()))
        .unwrap();
    let first = adapter.commit().unwrap();
    let measured = adapter.file_bytes("orders", &first).unwrap();
    assert!(measured > 0);
    let snapshot: i64 = first.as_str().parse().unwrap();
    drop(adapter);
    // `orders` is dropped after the snapshot, and `customers` created after it.
    let mut session = session(&catalog);
    session
        .execute(&sql!("DROP TABLE lake.orders"), &[])
        .unwrap();
    session
        .execute(&sql!("CREATE TABLE lake.customers AS SELECT 1 AS id"), &[])
        .unwrap();
    let at_first = file_bytes(session.as_mut(), &catalog, "orders", snapshot).unwrap();
    assert_eq!(at_first, measured);
    let later = file_bytes(session.as_mut(), &catalog, "customers", snapshot).unwrap();
    assert_eq!(later, 0);
}

#[cfg(test)]
/// `rows` of `(id, note)` as a stream of the columns `id` and `note`.
fn noted(rows: &[(i64, Option<i64>)]) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("note", DataType::Int64, true),
    ]));
    let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|row| row.0)));
    let notes: ArrayRef = Arc::new(Int64Array::from_iter(rows.iter().map(|row| row.1)));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![ids, notes]);
    Box::new(RecordBatchIterator::new([batch], schema))
}

#[cfg(test)]
/// The rows of `orders` at `version` as `(id, note)`, sorted.
fn notes(adapter: &DuckLakeAdapter, version: &VersionRef) -> Vec<(i64, Option<i64>)> {
    let mut rows = Vec::new();
    for batch in adapter.read_at("orders", version).unwrap() {
        let batch = batch.unwrap();
        let ids = batch
            .column_by_name("id")
            .unwrap()
            .as_primitive::<Int64Type>();
        let notes = batch
            .column_by_name("note")
            .unwrap()
            .as_primitive::<Int64Type>();
        rows.extend(
            ids.iter()
                .zip(notes.iter())
                .map(|(id, note)| (id.unwrap(), note)),
        );
    }
    rows.sort_unstable();
    rows
}

#[test]
fn mg_req_0285_1_write_adds_missing_columns() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    adapter
        .write("orders", WriteMode::Append, orders(vec![1, 2]))
        .unwrap();
    let first = adapter.commit().unwrap();

    // `note` is added by the write that brings it; the rows written before have NULL.
    adapter
        .write("orders", WriteMode::Append, noted(&[(3, Some(30))]))
        .unwrap();
    assert_eq!(ids(&adapter, &first), [1, 2]);
    let second = adapter.commit().unwrap();
    assert_eq!(
        notes(&adapter, &second),
        [(1, None), (2, None), (3, Some(30))]
    );
    assert_eq!(ids(&adapter, &first), [1, 2]);

    // A column the stream lacks stays, NULL in the new rows, with append and replace.
    adapter
        .write("orders", WriteMode::Append, orders(vec![4]))
        .unwrap();
    let third = adapter.commit().unwrap();
    assert_eq!(notes(&adapter, &third)[3], (4, None));
    adapter
        .write("orders", WriteMode::Replace, orders(vec![5]))
        .unwrap();
    let fourth = adapter.commit().unwrap();
    assert_eq!(notes(&adapter, &fourth), [(5, None)]);
}

/// The names of the schemas of `catalog` that DuckLake did not make itself.
#[cfg(test)]
fn schemas(catalog: &DuckLakeCatalog) -> i64 {
    let query = sql!(
        "SELECT count(*) AS found FROM duckdb_schemas() \
         WHERE database_name = 'lake' AND schema_name = 'mergus_snapshot'"
    );
    let batches = session(catalog).query_arrow(&query, &[]).unwrap();
    batches[0].column(0).as_primitive::<Int64Type>().value(0)
}

#[test]
fn mg_req_0211_2_a_snapshot_of_its_own_is_new_and_changes_nothing() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    adapter
        .write("orders", WriteMode::Append, orders(vec![1, 2]))
        .unwrap();
    let first = adapter.commit().unwrap();
    // A commit of nothing returns the version there is, which another run may have published.
    assert_eq!(adapter.commit().unwrap(), first);
    let second = adapter.snapshot().unwrap();
    let third = adapter.snapshot().unwrap();
    assert!(first != second && second != third && first != third);
    assert_eq!(ids(&adapter, &third), [1, 2]);
    drop(adapter);
    assert_eq!(schemas(&catalog), 0);

    // What a run stopped between the two statements left is dropped.
    session(&catalog)
        .execute(&sql!("CREATE SCHEMA lake.mergus_snapshot"), &[])
        .unwrap();
    assert_eq!(schemas(&catalog), 1);
    let mut adapter = open(&catalog).unwrap();
    adapter.snapshot().unwrap();
    drop(adapter);
    assert_eq!(schemas(&catalog), 0);
}
