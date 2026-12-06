//! MG-REQ-0456: the type of each raw column is decided on the first load and held after.

use arrow::datatypes::DataType;
use mergus_runtime::FileLoadError;
use serde_json::json;

use crate::world::{World, column, sorted, source};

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

/// MG-REQ-0456.1 and .2: a declared type wins; otherwise the narrowest type every file's type
/// casts to; a file where the column is all NULL gives no type; no type at all is VARCHAR.
fn first_load_infers() {
    let mut world = World::new("infer");
    let orders = source(json!({
        "path": "*.csv", "format": "csv", "columns": { "code": "VARCHAR" },
    }));
    world.write("a.csv", b"id,amount,code,empty,late\n1,10,7,,\n", 0);
    world.write("b.csv", b"id,amount,code,empty,late\n2,2.5,8,,9\n", 0);
    world.load(&orders).unwrap();
    assert_eq!(type_of(&world, "id"), DataType::Int64);
    assert_eq!(type_of(&world, "amount"), DataType::Float64);
    assert_eq!(type_of(&world, "code"), DataType::Utf8);
    assert_eq!(type_of(&world, "empty"), DataType::Utf8);
    assert_eq!(type_of(&world, "late"), DataType::Int64);
    assert_eq!(sorted(&world.current(), "code"), ["7", "8"]);
}

/// MG-REQ-0456.3 and .4: later CSV files are read with the raw types; a raw column a file
/// lacks is NULL and reported; a new column is added.
fn later_loads_hold() {
    let mut world = World::new("hold");
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.write("a.csv", b"id,amount\n1,10\n", 0);
    world.load(&orders).unwrap();
    assert_eq!(type_of(&world, "amount"), DataType::Int64);
    world.write("b.csv", b"id,note\n2,hello\n", 10);
    let outcome = world.load(&orders).unwrap();
    assert_eq!(type_of(&world, "id"), DataType::Int64);
    assert_eq!(
        outcome.missing_columns,
        [("b.csv".to_owned(), vec!["amount".to_owned()])]
    );
    assert_eq!(sorted(&world.current(), "amount"), ["10", "NULL"]);
    assert_eq!(sorted(&world.current(), "note"), ["NULL", "hello"]);
    // A later file is read with the raw BIGINT: text in it does not cast.
    world.write("c.csv", b"id,amount\n3,four\n", 20);
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0417"));
    assert!(error.to_string().contains("amount"));
}

/// MG-REQ-0456.3: a Parquet column whose type widens without loss is read into the raw type;
/// any other change stops the table naming the file, the column and both types.
fn parquet_widens_or_stops() {
    let mut world = World::new("widen");
    let location = world.location();
    let at = |name: &str| location.join(name).to_string_lossy().into_owned();
    let events = source(json!({ "path": "*.parquet", "format": "parquet" }));
    world.duckdb(&format!(
        "COPY (SELECT 1::BIGINT AS id, 1.5::DOUBLE AS amount) TO '{}' (FORMAT parquet)",
        at("a.parquet")
    ));
    world.load(&events).unwrap();
    world.duckdb(&format!(
        "COPY (SELECT 2::INTEGER AS id, 2.5::FLOAT AS amount) TO '{}' (FORMAT parquet)",
        at("b.parquet")
    ));
    world.load(&events).unwrap();
    assert_eq!(type_of(&world, "id"), DataType::Int64);
    assert_eq!(sorted(&world.current(), "id"), ["1", "2"]);
    world.duckdb(&format!(
        "COPY (SELECT 'three' AS id, 3.5::DOUBLE AS amount) TO '{}' (FORMAT parquet)",
        at("c.parquet")
    ));
    let error = world.load(&events).unwrap_err();
    assert_eq!(error.code(), Some("MG-0405"));
    assert!(matches!(
        &error,
        FileLoadError::Incompatible { file, column, raw_type, file_type }
            if file == "c.parquet" && column == "id" && raw_type == "BIGINT" && file_type == "VARCHAR"
    ));
    assert_eq!(column(&world.current(), "id").len(), 2);
}
