//! MG-REQ-0460: what a load reads back from raw grows with the rows it reads from the source,
//! never with the loads before it.

#![cfg(test)]

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::{RecordBatch, RecordBatchReader};
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, RowFilter, StorageAdapter,
    VersionRef, WriteMode,
};
use mergus_load::{LOADS, Stores, TableLoad, load_table};
use mergus_source::DEFAULT_OVERLAP;
use serde_json::json;

use super::fixture::{Row, attach_after, declared, row, source};
use super::memory::Memory;
use super::world::{World, versions};

/// Raw in memory, which counts the rows its reads give and the largest batch written.
#[derive(Default)]
struct Counting {
    inner: Memory,
    read: Arc<AtomicUsize>,
}

/// A stream whose rows are counted as they are taken; its schema alone counts none.
struct Counted {
    rows: BatchStream,
    read: Arc<AtomicUsize>,
}

impl Iterator for Counted {
    type Item = Result<RecordBatch, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        let batch = self.rows.next();
        if let Some(Ok(batch)) = &batch {
            self.read.fetch_add(batch.num_rows(), Ordering::SeqCst);
        }
        batch
    }
}

impl RecordBatchReader for Counted {
    fn schema(&self) -> SchemaRef {
        self.rows.schema()
    }
}

impl Counting {
    fn counted(&self, rows: BatchStream) -> BatchStream {
        Box::new(Counted {
            rows,
            read: Arc::clone(&self.read),
        })
    }
}

impl StorageAdapter for Counting {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        self.inner.write(table, mode, data)
    }

    fn write_rows(
        &mut self,
        table: &str,
        version: Option<&VersionRef>,
        key: &[String],
        replaced: BatchStream,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        self.inner.write_rows(table, version, key, replaced, data)
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.inner.commit()
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.inner.discard()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.inner.pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        Ok(self.counted(self.inner.read_at(table, version)?))
    }

    fn read_rows_at(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        let read = self.inner.read_rows_at(table, version, rows)?;
        // The marks of its earlier loads are no rows of the load.
        Ok(if table == LOADS {
            read
        } else {
            self.counted(read)
        })
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.inner.expire(retention)
    }
}

/// Loads `rows`, whose watermark before is at the hour `before`, in one chunk; returns the
/// rows of the store the load read.
#[cfg(test)]
fn load(world: &mut World, raw: &mut Counting, rows: &[Row], before: Option<i64>) -> usize {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let earlier: Vec<i64> = before.into_iter().collect();
    let all = ["sale_id", "amount", "updated_at", "removed"];
    let mut attached = attach_after(rows, &earlier, Some(100), DEFAULT_OVERLAP, &all, Vec::new());
    let commits = raw.inner.commits();
    let load = TableLoad {
        source: &source,
        table: &table,
        chunk_rows: NonZeroU32::new(100),
        version: (commits > 0).then(|| VersionRef::new(commits.to_string())),
        pii_key: None,
    };
    let mut stores = Stores {
        store: raw,
        clock: &world.clock,
        random: &world.random,
        cancel: None,
        witness: None,
        parts: world.work.parts(),
    };
    load_table(&mut stores, &mut attached, &load).unwrap();
    world.clock.advance(std::time::Duration::from_secs(60));
    raw.read.swap(0, Ordering::SeqCst)
}

/// MG-REQ-0460.2: 50 incremental loads of one chunk each; every load changes a row of the one
/// before it and reads back as many rows as the second.
#[test]
fn mg_req_0460_loads_filter_in_sql() {
    let mut world = World::new();
    let mut raw = Counting::default();
    let mut read = Vec::new();
    for at in 0..50_i64 {
        let first = at * 9;
        let rows: Vec<Row> = (first..first + 10)
            .map(|id| row(id, id + at, Some(at * 2)))
            .collect();
        let before = (at > 0).then(|| (at - 1) * 2);
        read.push(load(&mut world, &mut raw, &rows, before));
    }
    // The first load finds no current table to change, and reads back nothing of what it read:
    // that is in the work folder. Each one after it does the same work.
    let (first, second) = (read[0], read[1]);
    assert_eq!(first, 0, "{read:?}");
    assert!((1..=30).contains(&second), "{read:?}");
    assert!(read[1..].iter().all(|read| *read == second), "{read:?}");
    // Every row is current, those read twice with their last amount.
    let current = raw.inner.latest("raw.sales");
    assert_eq!(current.num_rows(), 451);
    let current = versions(&current);
    assert!(current.contains(&(9, 10, false)) && current.contains(&(450, 499, false)));
}
