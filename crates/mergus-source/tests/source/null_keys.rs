//! MG-REQ-0417.1 on the reads of a keyed table: the rows with a NULL in a key column are
//! counted before the first chunk, and a non-zero count stops the load.

use std::num::NonZeroU32;
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use mergus_ports::{Database, DatabaseLocation, SqlValue};
use mergus_project::{ConfigFile, Source};
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{
    AttachedSource, DatabaseEngine, EngineIdentity, ExtractError, IncrementalReader, Start,
    declared_tables,
};
use serde_json::{Value, json};

const DESCRIBE: &str = "SELECT column_name, column_type FROM (DESCRIBE \"erp\".\"sales\")";
const COUNT: &str =
    "SELECT count(*) FROM \"erp\".\"sales\" WHERE \"region\" IS NULL OR \"sale_id\" IS NULL";

#[cfg(test)]
fn source(table: Value) -> Source {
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

#[cfg(test)]
/// A simulated source whose `sales` has the key columns and `amount`, and `nulls` rows with
/// a NULL key.
fn database(nulls: i64) -> SimDatabase {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let names: ArrayRef = Arc::new(StringArray::from(vec!["region", "sale_id", "amount"]));
    let types: ArrayRef = Arc::new(StringArray::from(vec!["VARCHAR", "BIGINT", "BIGINT"]));
    database.record_query(
        DESCRIBE,
        Vec::new(),
        vec![RecordBatch::try_from_iter([("column_name", names), ("column_type", types)]).unwrap()],
    );
    let count: ArrayRef = Arc::new(Int64Array::from(vec![nulls]));
    database.record_query(
        COUNT,
        Vec::new(),
        vec![RecordBatch::try_from_iter([("count_star()", count)]).unwrap()],
    );
    database
}

#[cfg(test)]
fn attach(database: &SimDatabase) -> AttachedSource {
    AttachedSource {
        connection: database.connect(&DatabaseLocation::InMemory).unwrap(),
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    }
}

#[cfg(test)]
fn chunked() -> Start {
    Start {
        chunk_rows: NonZeroU32::new(2),
        ..Start::default()
    }
}

#[test]
fn mg_req_0417_keyset_pagination_stops_on_null_keys() {
    let source = source(json!({ "key": ["region", "sale_id"] }));
    let table = declared_tables(&source).remove(0);
    let database = database(3);
    let mut attached = attach(&database);
    let error = IncrementalReader::open(&mut attached, &source, &table, chunked()).unwrap_err();
    assert!(
        matches!(error, ExtractError::NullKeys { count: 3, .. }),
        "{error:?}"
    );
    assert_eq!(error.code(), Some("MG-0420"));
    let message = error.to_string();
    for part in ["`erp`", "`sales`", "`region`", "`sale_id`", "3 rows"] {
        assert!(message.contains(part), "{message}");
    }
    let queried = database.queried();
    assert_eq!(queried.last().map(|(sql, _)| sql.as_str()), Some(COUNT));
    assert!(!queried.iter().any(|(sql, _)| sql.starts_with("SELECT *")));
}

#[test]
fn mg_req_0417_keyset_pagination_counts_null_keys_first() {
    let source = source(json!({ "key": ["region", "sale_id"] }));
    let table = declared_tables(&source).remove(0);
    let database = database(0);
    let first = "SELECT * FROM \"erp\".\"sales\" ORDER BY \"region\", \"sale_id\" LIMIT ?";
    database.record_query(first, vec![SqlValue::Integer(2)], Vec::new());
    let mut attached = attach(&database);
    let mut reader = IncrementalReader::open(&mut attached, &source, &table, chunked()).unwrap();
    let chunk = reader.next_chunk().unwrap().unwrap();
    assert!(chunk.last);
    let sql: Vec<String> = database.queried().into_iter().map(|(sql, _)| sql).collect();
    assert_eq!(sql, [DESCRIBE, COUNT, first]);
}

#[test]
fn mg_req_0417_keyset_pagination_counts_nothing_without_key() {
    let source = source(json!({}));
    let table = declared_tables(&source).remove(0);
    let database = database(5);
    database.record_query("SELECT * FROM \"erp\".\"sales\"", Vec::new(), Vec::new());
    let mut attached = attach(&database);
    let mut reader = IncrementalReader::open(&mut attached, &source, &table, chunked()).unwrap();
    assert!(reader.next_chunk().unwrap().unwrap().last);
    assert!(!database.queried().iter().any(|(sql, _)| sql == COUNT));
}
