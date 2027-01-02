//! MG-REQ-0285.2 on a real DuckLake catalog: the rows of given keys are read and replaced in
//! SQL. The tests return at once when the `ducklake` extension is not cached and cannot be
//! downloaded, except in CI.

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::Int64Type;
use mergus_adapter::{AdapterError, BatchStream, RowFilter, StorageAdapter, VersionRef, WriteMode};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::DuckLakeCatalog;

use crate::real::{open, scratch};

/// A row `(shop, id, amount)`; `shop` and `id` are its key.
type Row = (Option<i64>, i64, i64);

/// An adapter on a new catalog.
#[cfg(test)]
fn adapter() -> Option<DuckLakeAdapter> {
    let dir = scratch();
    open(&DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    })
}

#[cfg(test)]
fn batch(rows: &[Row]) -> RecordBatch {
    let shops: ArrayRef = Arc::new(Int64Array::from_iter(rows.iter().map(|row| row.0)));
    let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|row| row.1)));
    let amounts: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|row| row.2)));
    let columns = [("shop", shops), ("id", ids), ("amount", amounts)];
    let columns = columns.map(|(name, column)| (name, column, true));
    RecordBatch::try_from_iter_with_nullable(columns).unwrap()
}

fn stream(batch: RecordBatch) -> BatchStream {
    let schema = batch.schema();
    Box::new(RecordBatchIterator::new([Ok(batch)], schema))
}

/// The rows of `stream`, sorted.
#[cfg(test)]
fn rows(stream: BatchStream) -> Vec<Row> {
    let mut rows = Vec::new();
    for batch in stream {
        let batch = batch.unwrap();
        let column = |at: usize| batch.column(at).as_primitive::<Int64Type>().clone();
        let (shops, ids, amounts) = (column(0), column(1), column(2));
        let shops = shops.iter();
        let values = ids.values().iter().zip(amounts.values());
        rows.extend(
            shops
                .zip(values)
                .map(|(shop, (id, amount))| (shop, *id, *amount)),
        );
    }
    rows.sort_unstable();
    rows
}

/// Commits `held` as the table `orders`.
#[cfg(test)]
fn commit(adapter: &mut DuckLakeAdapter, table: &str, held: &[Row]) -> VersionRef {
    let data = stream(batch(held));
    adapter.write(table, WriteMode::Append, data).unwrap();
    adapter.commit().unwrap()
}

const HELD: [Row; 4] = [
    (None, 1, 5),
    (Some(1), 1, 10),
    (Some(1), 2, 20),
    (Some(2), 1, 30),
];

#[test]
fn mg_req_0285_2_ducklake_reads_the_rows_of_keys() {
    let Some(mut adapter) = adapter() else {
        return;
    };
    let version = commit(&mut adapter, "orders", &HELD);
    let keys = batch(&[(None, 1, 0), (Some(1), 2, 0), (Some(9), 9, 0)]);
    let keys = RowFilter::Keys(keys.project(&[0, 1]).unwrap());
    let read = adapter.read_rows_at("orders", &version, &keys).unwrap();
    assert_eq!(rows(read), [(None, 1, 5), (Some(1), 2, 20)]);
}

#[test]
fn mg_req_0285_2_ducklake_replaces_the_rows_of_keys() {
    let Some(mut adapter) = adapter() else {
        return;
    };
    let version = commit(&mut adapter, "orders", &HELD);
    let replaced = stream(batch(&[(None, 1, 0), (Some(1), 2, 0), (Some(9), 9, 0)]));
    let data = stream(batch(&[(Some(1), 2, 21), (Some(3), 3, 33)]));
    let key = ["shop", "id"].map(str::to_owned);
    adapter
        .write_rows("orders", Some(&version), &key, replaced, data)
        .unwrap();
    let after = adapter.commit().unwrap();
    assert_eq!(
        rows(adapter.read_at("orders", &after).unwrap()),
        [
            (Some(1), 1, 10),
            (Some(1), 2, 21),
            (Some(2), 1, 30),
            (Some(3), 3, 33)
        ]
    );
    assert_eq!(rows(adapter.read_at("orders", &version).unwrap()), HELD);
}

/// MG-REQ-0252: a version made before the table has nothing of it; any other failure of a
/// read keeps its own error.
#[test]
fn mg_req_0252_a_version_before_the_table_is_unavailable() {
    let Some(mut adapter) = adapter() else {
        return;
    };
    let before = commit(&mut adapter, "orders", &HELD);
    let version = commit(&mut adapter, "customers", &HELD);
    let error = adapter.read_at("customers", &before).err().unwrap();
    assert!(
        matches!(error, AdapterError::VersionUnavailable { .. }),
        "{error}"
    );
    let filter = RowFilter::Load {
        column: "load_id".to_owned(),
        load_id: "a".to_owned(),
    };
    let error = adapter.read_rows_at("customers", &version, &filter);
    let error = error.err().unwrap();
    assert!(matches!(error, AdapterError::Storage(_)), "{error}");
}

/// MG-REQ-0906.4: a version of no row keeps its columns.
#[test]
fn mg_req_0906_4_a_table_of_no_row_keeps_its_schema() {
    let Some(mut adapter) = adapter() else {
        return;
    };
    let version = commit(&mut adapter, "orders", &[]);
    let read = adapter.read_at("orders", &version).unwrap();
    assert_eq!(read.schema(), batch(&[]).schema());
    assert_eq!(rows(read), []);
}
