//! MG-REQ-0906 on a real store: tables larger than the memory of the session, and a load that
//! another connection commits meanwhile. Each test returns at once when the `ducklake` extension
//! is not cached and cannot be downloaded, except in CI.

use std::num::NonZeroU32;
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::Int64Type;
use mergus_adapter::{BatchStream, StorageAdapter as _, VersionRef, WriteMode};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment};
use mergus_ports::{Database as _, Environment as _, FileSystem as _, SessionLimit, real};

use crate::named::{row, store};
use crate::real::{open, scratch};

/// The batches of a large table, the rows of each, and the columns after the first one.
const BATCHES: i64 = 40;
const ROWS: i64 = 50_000;
const COLUMNS: i64 = 11;

/// The memory of the session that writes, in bytes: half of a large table.
const MEMORY: u64 = 96 << 20;

/// A table of 192 MB that does not compress: the numbers of its rows, and columns of numbers
/// without order.
fn large() -> BatchStream {
    let batch = |of: i64| {
        let ids = of * ROWS..(of + 1) * ROWS;
        let columns = (0..=COLUMNS).map(|column| {
            let mixed = |id: i64| {
                let mixed = id
                    .wrapping_add(column << 40)
                    .wrapping_mul(-7_046_029_254_386_353_131);
                mixed ^ (mixed >> 29)
            };
            let values = ids
                .clone()
                .map(|id| if column == 0 { id } else { mixed(id) });
            let values: ArrayRef = Arc::new(Int64Array::from_iter_values(values));
            (format!("c{column}"), values)
        });
        RecordBatch::try_from_iter(columns).unwrap()
    };
    let schema = batch(0).schema();
    Box::new(RecordBatchIterator::new(
        (0..BATCHES).map(move |of| Ok(batch(of))),
        schema,
    ))
}

/// The rows of `table` at `version`, and the sum of their ids.
fn held(adapter: &DuckLakeAdapter, table: &str, version: &VersionRef) -> (usize, i64) {
    let read = adapter.read_at(table, version).unwrap();
    read.map(Result::unwrap).fold((0, 0), |(rows, sum), batch| {
        let ids = batch.column(0).as_primitive::<Int64Type>();
        (
            rows + batch.num_rows(),
            sum + ids.values().iter().sum::<i64>(),
        )
    })
}

/// A table of one row with the number `id`.
fn single(id: i64) -> BatchStream {
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![id]));
    let batch = RecordBatch::try_from_iter([("c0", ids)]).unwrap();
    let schema = batch.schema();
    Box::new(RecordBatchIterator::new([Ok(batch)], schema))
}

#[test]
fn mg_req_0906_6_tables_larger_than_memory_enter_in_one_commit() {
    let catalog = store();
    if open(&catalog).is_none() {
        return;
    }
    let spill = scratch();
    real::RealFileSystem.create_dir_all(&spill).unwrap();
    let limit = SessionLimit {
        memory: MEMORY,
        threads: NonZeroU32::new(2).unwrap(),
    };
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let database = database.spilling_to(&spill).unwrap();
    let database = database.limited_to(limit).unwrap();
    let clock = Arc::new(RealClock::new());
    let mut gold = DuckLakeAdapter::open(database.as_ref(), &catalog, clock).unwrap();
    gold.write("gold.first", WriteMode::Replace, single(1))
        .unwrap();
    let before = gold.commit().unwrap();

    for table in ["gold.first", "gold.second"] {
        gold.write(table, WriteMode::Replace, large()).unwrap();
    }
    // What was written is in no version until the commit, which makes one.
    assert_eq!(gold.latest().unwrap(), Some(before.clone()));
    let version = gold.commit().unwrap();
    let number = |version: &VersionRef| version.as_str().parse::<i64>().unwrap();
    assert_eq!(number(&version), number(&before) + 1);
    let rows = BATCHES * ROWS;
    let whole = (usize::try_from(rows).unwrap(), rows * (rows - 1) / 2);
    for table in ["gold.first", "gold.second"] {
        assert_eq!(held(&gold, table, &version), whole, "{table}");
    }
    assert_eq!(held(&gold, "gold.first", &before), (1, 1));
}

#[test]
fn mg_req_0906_5_a_load_committed_meanwhile_is_neither_lost_nor_mixed() {
    let catalog = store();
    let (Some(mut gold), Some(mut load)) = (open(&catalog), open(&catalog)) else {
        return;
    };
    load.write("raw.sales", WriteMode::Append, row(1, "first"))
        .unwrap();
    let read = load.commit().unwrap();

    // The publication has its rows, computed from the first load, when the second one commits.
    gold.write("gold.sales", WriteMode::Replace, row(1, "first"))
        .unwrap();
    load.write("raw.sales", WriteMode::Append, row(2, "second"))
        .unwrap();
    let meanwhile = load.commit().unwrap();
    let published = gold.commit().unwrap();

    // The version of the publication is its own, and holds both.
    assert_ne!(published, meanwhile);
    assert_eq!(held(&gold, "gold.sales", &published), (1, 1));
    assert_eq!(held(&gold, "raw.sales", &published), (2, 3));
    // What it was computed from is still read as it was.
    assert_eq!(held(&gold, "raw.sales", &read), (1, 1));
    assert!(gold.unchanged_since("raw.sales", &read, &read).unwrap());
    assert!(
        !gold
            .unchanged_since("raw.sales", &read, &published)
            .unwrap()
    );

    // The other way round: the load does not lose a publication either.
    load.write("raw.sales", WriteMode::Append, row(3, "third"))
        .unwrap();
    gold.write("gold.sales", WriteMode::Replace, row(2, "second"))
        .unwrap();
    gold.commit().unwrap();
    let last = load.commit().unwrap();
    assert_eq!(held(&load, "gold.sales", &last), (1, 2));
    assert_eq!(held(&load, "raw.sales", &last), (3, 6));
}
