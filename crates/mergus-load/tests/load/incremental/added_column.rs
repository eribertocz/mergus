//! MG-REQ-0407.3: a source column added after a table's first load is not a breaking change;
//! the table loads, and the rows raw held before it have no value for it.

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::Int64Type;
use mergus_ports::{Database, DatabaseLocation};
use mergus_project::{ConfigFile, Source};
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, declared_tables};
use serde_json::json;

use crate::incremental::world::World;

#[cfg(test)]
/// The source `erp` declaring `stock`, keyed by `id`.
fn source() -> Source {
    let value = json!({
        "kind": "database",
        "engine": "duckdb",
        "tables": { "stock": { "key": "id", "deletes": "none" } },
    });
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "code/sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

#[cfg(test)]
/// The source table `stock` whose `BIGINT` columns are `names`, holding `rows`.
fn attached(names: &[&str], rows: &[&[i64]]) -> AttachedSource {
    let rows: Vec<Vec<Option<i64>>> = rows
        .iter()
        .map(|row| row.iter().copied().map(Some).collect())
        .collect();
    attached_with(names, &rows)
}

#[cfg(test)]
/// [`attached`] with NULLs.
fn attached_with(names: &[&str], rows: &[Vec<Option<i64>>]) -> AttachedSource {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let text = |values: Vec<&str>| Arc::new(StringArray::from(values)) as ArrayRef;
    let described = RecordBatch::try_from_iter([
        ("column_name", text(names.to_vec())),
        ("column_type", text(vec!["BIGINT"; names.len()])),
    ])
    .unwrap();
    database.record_query(
        "SELECT column_name, column_type FROM (DESCRIBE \"erp\".\"stock\")",
        Vec::new(),
        vec![described],
    );
    crate::incremental::fixture::record_no_null_keys(&database, "\"erp\".\"stock\"", "id");
    let columns = names.iter().enumerate().map(|(index, name)| {
        let values = rows.iter().map(|row| row[index]).collect::<Vec<_>>();
        (*name, Arc::new(Int64Array::from(values)) as ArrayRef)
    });
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    database.record_query("SELECT * FROM \"erp\".\"stock\"", Vec::new(), vec![batch]);
    let connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    AttachedSource {
        connection,
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    }
}

#[cfg(test)]
/// The values of the `Int64` column `column` of `batch`, `None` for NULL.
fn values(batch: &RecordBatch, column: &str) -> Vec<Option<i64>> {
    batch
        .column_by_name(column)
        .unwrap()
        .as_any()
        .downcast_ref::<arrow::array::PrimitiveArray<Int64Type>>()
        .unwrap()
        .iter()
        .collect()
}

#[cfg(test)]
/// `rows` sorted by `id`.
fn by_id(rows: &RecordBatch) -> RecordBatch {
    let ids = values(rows, "id");
    let mut order: Vec<u32> = (0..u32::try_from(rows.num_rows()).unwrap()).collect();
    order.sort_by_key(|&row| ids[row as usize]);
    let indices = arrow::array::UInt32Array::from(order);
    arrow::compute::take_record_batch(rows, &indices).unwrap()
}

#[test]
fn mg_req_0407_3_added_column_loads() {
    let source = source();
    let table = declared_tables(&source).remove(0);
    let mut world = World::new();
    let mut first = attached(&["id", "units"], &[&[1, 10], &[2, 20]]);
    world.load(&mut first, &source, &table, None, None).unwrap();

    // `shelf` is added to the source; row 2 changes, row 3 is new, row 1 is unchanged.
    let mut second = attached(
        &["id", "units", "shelf"],
        &[&[1, 10, 7], &[2, 21, 8], &[3, 30, 9]],
    );
    world
        .load(&mut second, &source, &table, None, None)
        .unwrap();
    let current = by_id(&world.store.latest("raw.erp__stock"));
    assert_eq!(values(&current, "id"), [Some(1), Some(2), Some(3)]);
    assert_eq!(values(&current, "units"), [Some(10), Some(21), Some(30)]);
    assert_eq!(values(&current, "shelf")[1..], [Some(8), Some(9)]);
}

#[test]
fn mg_req_1355_a_new_column_is_written_though_no_row_changed() {
    let source = source();
    let table = declared_tables(&source).remove(0);
    let mut world = World::new();
    let mut first = attached(&["id", "units"], &[&[1, 10], &[2, 20]]);
    world.load(&mut first, &source, &table, None, None).unwrap();
    // The same rows, with one more column that has no value yet.
    let rows = [vec![Some(1), Some(10), None], vec![Some(2), Some(20), None]];
    let mut second = attached_with(&["id", "units", "shelf"], &rows);
    world
        .load(&mut second, &source, &table, None, None)
        .unwrap();
    let current = world.store.latest("raw.erp__stock");
    assert!(current.column_by_name("shelf").is_some(), "{current:?}");
    assert_eq!(values(&by_id(&current), "units"), [Some(10), Some(20)]);
}
