//! MG-REQ-0456: the type of each raw column is decided on the first load and held after.

#![cfg(test)]

use arrow::datatypes::DataType;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_runtime::FileLoadError;
use serde_json::json;

use crate::files::world::{World, column, sorted, source};

/// The Arrow type of raw column `name` of the current table of `world`.
fn type_of(world: &World, name: &str) -> DataType {
    world
        .current()
        .schema()
        .field_with_name(name)
        .unwrap()
        .data_type()
        .clone()
}

#[test]
fn mg_req_0456_types_inferred_once_then_held() {
    first_load_infers();
    later_loads_hold();
    parquet_widens_or_stops();
}

/// MG-REQ-0456.1 and .2: a declared type wins, read from the file's text; otherwise the
/// narrowest type every file's type widens to without loss, else VARCHAR; a file where the
/// column is all NULL gives no type; no type at all is VARCHAR.
fn first_load_infers() {
    let mut world = World::new("infer");
    let orders = source(json!({
        "path": "*.csv", "format": "csv", "columns": { "code": "VARCHAR" },
    }));
    world.write(
        "a.csv",
        b"id,amount,code,empty,late,day\n1,10,007,,,2026-01-02\n",
    );
    world.write(
        "b.csv",
        b"id,amount,code,empty,late,day\n2,2.5,008,,9,2026-01-03 10:00:00\n",
    );
    world.load(&orders).unwrap();
    assert_eq!(type_of(&world, "id"), DataType::Int64);
    // BIGINT and DOUBLE: no lossless widening joins them.
    assert_eq!(type_of(&world, "amount"), DataType::Utf8);
    assert_eq!(sorted(&world.current(), "amount"), ["10", "2.5"]);
    assert!(matches!(
        type_of(&world, "day"),
        DataType::Timestamp(_, None)
    ));
    assert_eq!(type_of(&world, "code"), DataType::Utf8);
    assert_eq!(type_of(&world, "empty"), DataType::Utf8);
    assert_eq!(type_of(&world, "late"), DataType::Int64);
    assert_eq!(sorted(&world.current(), "code"), ["007", "008"]);
}

/// A declared type that is none stops the table, naming a file that has the column
/// (MG-REQ-0007).
#[test]
fn mg_req_0007_a_declared_type_that_is_none_stops_the_table() {
    let mut world = World::new("no-type");
    let orders = source(json!({
        "path": "*.csv", "format": "csv", "columns": { "amount": "INT); DROP" },
    }));
    world.write("a.csv", b"id\n1\n");
    world.write("b.csv", b"id,amount\n2,20\n");
    let error = world.load(&orders).unwrap_err().to_string();
    assert!(
        error.contains("b.csv") && !error.contains("a.csv"),
        "{error}"
    );
}

/// MG-REQ-0456.3 and .4: later CSV files are read with the raw types; a raw column a file
/// lacks is NULL and reported; a new column is added.
fn later_loads_hold() {
    let mut world = World::new("hold");
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.write("a.csv", b"id,amount,day\n1,10,2026-01-02\n");
    world.load(&orders).unwrap();
    assert_eq!(type_of(&world, "amount"), DataType::Int64);
    assert_eq!(type_of(&world, "day"), DataType::Date32);
    world.write("b.csv", b"id,note\n2,hello\n");
    let outcome = world.load(&orders).unwrap();
    assert_eq!(type_of(&world, "id"), DataType::Int64);
    assert_eq!(
        outcome.missing_columns,
        [(
            "b.csv".to_owned(),
            vec!["amount".to_owned(), "day".to_owned()]
        )]
    );
    assert_eq!(sorted(&world.current(), "amount"), ["10", "NULL"]);
    assert_eq!(sorted(&world.current(), "note"), ["NULL", "hello"]);
    // A later value that does not fit its raw type fails, never rounded or truncated: text
    // or 1.5 in the raw BIGINT, a time of day in the raw DATE.
    for (file, contents, column) in [
        ("c.csv", "id,amount\n3,four\n", "amount"),
        ("d.csv", "id,amount\n4,1.5\n", "amount"),
        ("e.csv", "id,day\n5,2026-01-04 10:00:00\n", "day"),
    ] {
        world.write(file, contents.as_bytes());
        let error = world.load(&orders).unwrap_err();
        assert_eq!(error.code(), Some("MG-0417"));
        let message = error.to_string();
        assert!(
            message.contains(file) && message.contains(column),
            "{message}"
        );
        RealFileSystem
            .remove_file(&world.location().join(file))
            .unwrap();
    }
    // A declared type cannot write SQL.
    let payload = "STRUCT(\"(\" INTEGER)) AS a, 42 AS b, TRY_CAST(1 AS STRUCT(\")\" INTEGER)";
    let mut world = World::new("payload");
    world.write("a.csv", b"id\n1\n");
    let declared =
        source(json!({ "path": "*.csv", "format": "csv", "columns": { "id": payload } }));
    let error = world.load(&declared).unwrap_err();
    assert_eq!(error.code(), Some("MG-0417"));
    assert!(error.to_string().contains("is not a DuckDB type"));
}

/// MG-REQ-0456.3: a Parquet column whose type widens without loss is read into the raw type;
/// any other change stops the table naming the file, the column and both types.
fn parquet_widens_or_stops() {
    let mut world = World::new("widen");
    let events = source(json!({ "path": "*.parquet", "format": "parquet" }));
    world.duckdb(&[(
        "COPY (SELECT 1::BIGINT AS id, 1.5::DOUBLE AS amount) TO ? (FORMAT parquet)",
        Some("a.parquet"),
    )]);
    world.load(&events).unwrap();
    world.duckdb(&[(
        "COPY (SELECT 2::INTEGER AS id, 2.5::FLOAT AS amount) TO ? (FORMAT parquet)",
        Some("b.parquet"),
    )]);
    world.load(&events).unwrap();
    assert_eq!(type_of(&world, "id"), DataType::Int64);
    assert_eq!(sorted(&world.current(), "id"), ["1", "2"]);
    world.duckdb(&[(
        "COPY (SELECT 'three' AS id, 3.5::DOUBLE AS amount) TO ? (FORMAT parquet)",
        Some("c.parquet"),
    )]);
    let error = world.load(&events).unwrap_err();
    assert_eq!(error.code(), Some("MG-0405"));
    assert!(matches!(
        &error,
        FileLoadError::Incompatible { file, column, raw_type, file_type }
            if file == "c.parquet" && column == "id" && raw_type == "BIGINT" && file_type == "VARCHAR"
    ));
    assert_eq!(column(&world.current(), "id").len(), 2);
}
