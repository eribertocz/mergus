//! A pinned read, the adapter's `read_at`, against a direct read of the same DuckLake
//! snapshot: a new session that attaches the catalog read-only at that snapshot and reads
//! the table, as a segment does.

use std::sync::Arc;

use arrow::array::{RecordBatch, RecordBatchIterator};
use mergus_adapter::{AdapterError, StorageAdapter, VersionRef, WriteMode};
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeError};
use mergus_ports::real::RealClock;
use mergus_ports::{Database, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, PortError, sql};

use crate::differential::draw::{Draw, orders, orders_schema};
use crate::differential::encrypted::Encrypted;
use crate::differential::real::{Real, scratch};
use crate::differential::rows::{Rows, same_result};

/// The table the versions are written to.
const TABLE: &str = "orders";

/// Writes between two and five versions of `orders` drawn from `seed`, each appended or
/// replacing the table, then compares the pinned and the direct read of every version.
pub fn agree(real: &Real, seed: u64) {
    let dir = scratch("pinned");
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
    };
    let Some(mut adapter) = open(real, &catalog) else {
        return;
    };
    let draw = Draw::new(seed, 4);
    let mut versions: Vec<VersionRef> = Vec::new();
    for _ in 0..draw.between(2, 5) {
        let mode = if versions.is_empty() || draw.chance(70) {
            WriteMode::Append
        } else {
            WriteMode::Replace
        };
        let batches = orders(&draw).into_iter().map(Ok);
        let stream = Box::new(RecordBatchIterator::new(batches, orders_schema()));
        adapter.write(TABLE, mode, stream).unwrap();
        versions.push(adapter.commit().unwrap());
    }
    let pinned: Vec<Rows> = versions
        .iter()
        .map(|version| {
            let batches: Vec<RecordBatch> = adapter
                .read_at(TABLE, version)
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows(&batches)
        })
        .collect();
    // The adapter's session is closed before another opens the catalog.
    drop(adapter);
    for (version, pinned) in versions.iter().zip(pinned) {
        let direct = direct(&real.database, &catalog, version);
        let pair = format!("pinned read / direct read of version {}", version.as_str());
        same_result(&pair, seed, false, pinned, direct);
    }
}

/// The adapter on `catalog`, attached encrypted as the runtime attaches its zones. `None`
/// when the `ducklake` extension cannot be installed and `CI` is unset.
pub fn open(real: &Real, catalog: &DuckLakeCatalog) -> Option<DuckLakeAdapter> {
    let database = Encrypted(&real.database);
    match DuckLakeAdapter::open(&database, catalog, Arc::new(RealClock::new())) {
        Ok(adapter) => Some(adapter),
        Err(AdapterError::Storage(error))
            if !real.in_ci
                && matches!(
                    error.downcast_ref::<DuckLakeError>(),
                    Some(DuckLakeError::Port(PortError::ExtensionUnavailable { .. }))
                ) =>
        {
            eprintln!("skipped outside CI: the `ducklake` extension is unavailable: {error}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// The rows of the table at `version`, read by a new session that attaches `catalog`
/// read-only at that snapshot.
fn direct(database: &dyn Database, catalog: &DuckLakeCatalog, version: &VersionRef) -> Rows {
    let snapshot: i64 = version.as_str().parse().unwrap();
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: Some(snapshot),
    };
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    session.attach_ducklake_encrypted(catalog, &access).unwrap();
    let batches = session
        .query_arrow(&sql!("SELECT * FROM \"lake\".\"orders\""), &[])
        .unwrap();
    rows(&batches)
}

/// The rows of `batches`, with the columns of the first batch. A read of no batch gives no
/// columns, so it takes those of `orders`, on either side.
fn rows(batches: &[RecordBatch]) -> Rows {
    let schema = batches
        .first()
        .map_or_else(orders_schema, RecordBatch::schema);
    Rows::of(&schema, batches)
}
