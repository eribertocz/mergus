//! MG-REQ-0415.3, MG-REQ-0420 and MG-REQ-0460.3: DuckDB finds the deleted and the very late
//! keys of a `compare`, asked of the real DuckDB.

#![cfg(test)]

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, BooleanArray, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::Int64Type;
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseLocation, ResultColumn, SqlText, Timestamp, sql};
use mergus_project::{ConfigFile, Source};
use mergus_source::{
    AttachedSource, DatabaseEngine, EngineIdentity, Found, IncrementalReader, Start,
    declared_tables,
};
use serde_json::{Value, json};

/// 2026-01-10T00:00:00Z.
const NOW: i128 = 1_768_003_200_000_000_000;

/// The source `erp` whose `sales`, keyed by two columns, holds `rows` as SQL values.
#[cfg(test)]
fn attached(rows: &str) -> AttachedSource {
    let database = RealDatabase::new(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for statement in [
        sql!("CREATE SCHEMA erp"),
        sql!("CREATE TABLE erp.sales (shop VARCHAR, id BIGINT, \"at\" TIMESTAMP)"),
        sql!(
            "INSERT INTO erp.sales VALUES {rows}",
            rows = SqlText::external(rows)
        ),
    ] {
        connection.execute(&statement, &[]).unwrap();
    }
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
fn source(options: &Value) -> Source {
    let mut table = json!({ "key": ["shop", "id"], "incremental": "at", "deletes": "compare" });
    for (name, value) in options.as_object().unwrap() {
        table[name] = value.clone();
    }
    let value = json!({ "kind": "database", "engine": "duckdb", "tables": { "sales": table } });
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "code/sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

/// Raw rows `(shop, id, day of January 2026)`, their timestamps in microseconds.
#[cfg(test)]
fn raw(rows: &[(&str, i64, i64)]) -> RecordBatch {
    let shops: ArrayRef = Arc::new(StringArray::from_iter_values(rows.iter().map(|row| row.0)));
    let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|row| row.1)));
    let day = 86_400_000_000;
    let start = 1_767_225_600_000_000;
    let at = rows.iter().map(|row| start + (row.2 - 1) * day);
    let at: ArrayRef = Arc::new(arrow::array::TimestampMicrosecondArray::from_iter_values(
        at,
    ));
    RecordBatch::try_from_iter([("shop", shops), ("id", ids), ("at", at)]).unwrap()
}

fn columns() -> Vec<ResultColumn> {
    [("shop", "VARCHAR"), ("id", "BIGINT"), ("at", "TIMESTAMP")]
        .into_iter()
        .map(|(name, data_type)| ResultColumn {
            name: name.to_owned(),
            data_type: data_type.to_owned(),
        })
        .collect()
}

/// The compare of the source `rows` with the current rows `current` and the rows `loaded`
/// of the load, the last of which is a delete when `deletes`.
#[cfg(test)]
fn found(
    rows: &str,
    options: &Value,
    current: &RecordBatch,
    loaded: &RecordBatch,
    since: &str,
) -> Found {
    let mut attached = attached(rows);
    let source = source(options);
    let table = declared_tables(&source).remove(0);
    let start = Start {
        watermark: Some(since.to_owned()),
        ..Start::default()
    };
    let mut reader = IncrementalReader::open(&mut attached, &source, &table, start).unwrap();
    let now = Timestamp::from_unix_nanos(NOW);
    let mut comparison = reader.comparison(&columns(), now).unwrap();
    let shown = format!("{comparison:?}");
    assert_eq!(shown, "Comparison { table: \"sales\", .. }");
    comparison.current(current).unwrap();
    let live = BooleanArray::from(vec![false; loaded.num_rows()]);
    comparison.loaded(loaded, live).unwrap();
    comparison.find().unwrap()
}

/// The keys of a page, sorted.
#[cfg(test)]
fn page(found: &mut Found, first: i64, rows: i64, loaded: Option<bool>) -> Vec<(String, i64)> {
    let mut keys: Vec<(String, i64)> = found
        .page(first, rows, loaded)
        .unwrap()
        .iter()
        .flat_map(|batch| {
            let ids = batch.column(1).as_primitive::<Int64Type>().clone();
            let shops = batch.column(0).as_string::<i32>().clone();
            (0..batch.num_rows())
                .map(|row| (shops.value(row).to_owned(), ids.value(row)))
                .collect::<Vec<_>>()
        })
        .collect();
    keys.sort();
    keys
}

#[test]
fn mg_req_0460_3_duckdb_finds_the_deleted_and_the_late_keys() {
    // Of the current rows a/2 left the source; b/1 is of another shop; the load read a/3,
    // whose row the source deleted since; c/9 is older than the reads and not in raw.
    let rows = "('a', 1, '2026-01-02'), ('b', 1, '2026-01-02'), ('a', 4, '2026-01-08'), \
                ('c', 9, '2026-01-03'), ('c', 8, '2026-01-01')";
    let current = raw(&[("a", 1, 2), ("a", 2, 2), ("b", 1, 2)]);
    let loaded = raw(&[("a", 3, 8), ("a", 4, 8)]);
    let options = json!({});
    let mut found = found(rows, &options, &current, &loaded, "2026-01-08 00:00:00");
    let shown = format!("{found:?}");
    assert!(
        shown.starts_with("Found { deleted: 2, late: Some("),
        "{shown}"
    );
    assert_eq!((found.deleted, found.deleted_loaded), (2, 1));
    let key = |shop: &str, id| (shop.to_owned(), id);
    assert_eq!(page(&mut found, 0, 10, None), [key("a", 2), key("a", 3)]);
    assert_eq!(page(&mut found, 0, 10, Some(false)), [key("a", 2)]);
    assert_eq!(page(&mut found, 0, 10, Some(true)), [key("a", 3)]);
    // Two pages of one key hold both.
    let mut both = page(&mut found, 0, 1, None);
    both.extend(page(&mut found, 1, 1, None));
    both.sort();
    assert_eq!(both, [key("a", 2), key("a", 3)]);
    let mut again = found.again().unwrap();
    let live = again.without_deleted(&loaded).unwrap();
    assert_eq!(live, loaded.slice(1, 1));
    let none = loaded.slice(0, 0);
    assert_eq!(again.without_deleted(&none).unwrap(), none);
    let late = found.late.clone().unwrap();
    assert_eq!(
        (late.count, late.oldest.as_str()),
        (2, "2026-01-01 00:00:00")
    );
    // Every connection sees the tables until the compare is closed.
    found.close().unwrap();
    again.page(0, 10, None).unwrap_err();
}

#[test]
fn mg_req_0460_3_a_window_bounds_both_sides() {
    // `now − 3 days` is January 7: a/1 left the source but is older than the window.
    let rows = "('a', 3, '2026-01-09')";
    let current = raw(&[("a", 1, 2), ("a", 2, 8), ("a", 3, 9)]);
    let options = json!({ "delete_window": "3 days" });
    let mut found = found(rows, &options, &current, &raw(&[]), "2026-01-09 00:00:00");
    assert_eq!(page(&mut found, 0, 10, None), [("a".to_owned(), 2)]);
    assert!(found.late.is_none());
    // Nothing the load read is deleted: its rows pass as they are.
    let loaded = raw(&[("a", 3, 9)]);
    assert_eq!(found.without_deleted(&loaded).unwrap(), loaded);
}
