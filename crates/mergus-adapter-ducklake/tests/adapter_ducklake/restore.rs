//! A table written back as it was in an earlier version, on a real DuckLake catalog, as a publication
//! does with one that another left otherwise (MG-REQ-0906.4). One that held no row at that version
//! is written back too: its read keeps the table's columns.

use std::sync::Arc;

use arrow::array::{Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{BatchStream, StorageAdapter, WriteMode};
use mergus_ports::DuckLakeCatalog;

use crate::real::{open, scratch};

/// A stream of the column `id` holding `ids`, in one batch, or in none when empty.
fn ids(ids: Vec<i64>) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
    let batches: Vec<_> = (!ids.is_empty())
        .then(|| RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(Int64Array::from(ids))]))
        .into_iter()
        .collect();
    Box::new(RecordBatchIterator::new(batches, schema))
}

#[test]
fn mg_req_0906_4_an_empty_table_is_written_back_from_its_version() {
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
        .write("orders", WriteMode::Replace, ids(Vec::new()))
        .unwrap();
    let empty = adapter.commit().unwrap();
    adapter
        .write("orders", WriteMode::Replace, ids(vec![1, 2]))
        .unwrap();
    adapter.commit().unwrap();
    // The read of the empty version keeps the column of the table.
    let restored = adapter.read_at("orders", &empty).unwrap();
    let schema = restored.schema();
    assert_eq!(schema.fields().len(), 1);
    assert_eq!(schema.field(0).name(), "id");
    // Written back, it replaces the rows of the version after it.
    adapter
        .write("orders", WriteMode::Replace, restored)
        .unwrap();
    let version = adapter.commit().unwrap();
    let rows: usize = adapter
        .read_at("orders", &version)
        .unwrap()
        .map(|batch| batch.unwrap().num_rows())
        .sum();
    assert_eq!(rows, 0);
}
