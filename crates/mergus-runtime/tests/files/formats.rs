//! MG-REQ-0454: each format is read by DuckDB, strictly.

#![cfg(test)]

use arrow::datatypes::DataType;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_runtime::FileLoadError;
use serde_json::json;

use crate::world::{World, column, sorted, source};

#[test]
fn mg_req_0454_formats_read_strictly() {
    csv_dialects_per_file();
    csv_never_skips_a_row();
    json_lines_and_arrays();
    parquet_and_compression();
    empty_files_give_nothing();
}

/// MG-REQ-0454.1: each file's dialect is detected over the whole file, recorded, and a UTF-8
/// byte order mark is dropped; a declared key applies to every file.
fn csv_dialects_per_file() {
    let mut world = World::new("dialects");
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.write("a.csv", b"\xEF\xBB\xBFid;name\n1;x\n2;\"y;z\"\n");
    world.write("b.csv", b"id,name\n3,'w,v'\n");
    let outcome = world.load(&orders).unwrap();
    assert_eq!(sorted(&world.current(), "id"), ["1", "2", "3"]);
    assert_eq!(sorted(&world.current(), "name"), ["w,v", "x", "y;z"]);
    let dialects: Vec<serde_json::Value> = outcome
        .files
        .iter()
        .map(|file| serde_json::from_str(file.dialect.as_deref().unwrap()).unwrap())
        .collect();
    assert_eq!(dialects[0]["delimiter"], ";");
    assert_eq!(dialects[0]["header"], true);
    assert_eq!(dialects[0]["encoding"], "utf-8");
    assert_eq!(
        (&dialects[1]["delimiter"], &dialects[1]["quote"]),
        (&json!(","), &json!("'"))
    );

    let mut world = World::new("declared");
    let legacy = source(json!({
        "path": "*.txt", "format": "csv", "header": false, "names": ["id", "amount"],
        "delimiter": "|",
    }));
    world.write("l.txt", b"1|10\n2|20\n");
    let outcome = world.load(&legacy).unwrap();
    assert_eq!(sorted(&world.current(), "amount"), ["10", "20"]);
    let dialect: serde_json::Value =
        serde_json::from_str(outcome.files[0].dialect.as_deref().unwrap()).unwrap();
    assert_eq!(
        (&dialect["delimiter"], &dialect["header"]),
        (&json!("|"), &json!(false))
    );
}

/// A record with too many fields, or a value that does not cast, fails the table naming the
/// file and the line or record; no row is skipped and none of the file is loaded.
fn csv_never_skips_a_row() {
    let mut world = World::new("strict");
    let orders = source(json!({ "path": "*.csv", "format": "csv", "delimiter": "," }));
    world.write("a.csv", b"id,name\n1,x\n2,y,z\n3,w\n");
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0417"));
    assert!(matches!(&error, FileLoadError::Read(read) if read.to_string().contains("a.csv")));
    assert!(world.raw.commits() == 0);

    let mut world = World::new("cast");
    world.write("a.csv", b"id,name\n1,x\n");
    world.load(&orders).unwrap();
    world.write("b.csv", b"id,name\n2,y\nseven,z\n");
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0417"));
    let message = error.to_string();
    assert!(
        message.contains("b.csv") && message.contains("record 2"),
        "{message}"
    );
    assert_eq!(sorted(&world.current(), "id"), ["1"]);
}

/// MG-REQ-0454.2: one object per line or one array of objects; nested values keep DuckDB's
/// `STRUCT` and `LIST`; an absent key is NULL; a record that is not an object fails.
fn json_lines_and_arrays() {
    let mut world = World::new("json");
    let tickets = source(json!({ "path": "*.json*", "format": "json" }));
    world.write(
        "a.jsonl",
        b"{\"id\":1,\"tags\":{\"names\":[\"x\",\"y\"]}}\n{\"id\":2}\n",
    );
    world.write("b.json", b"[{\"id\":3,\"tags\":{\"names\":[]}}]");
    world.load(&tickets).unwrap();
    let current = world.current();
    assert_eq!(sorted(&current, "id"), ["1", "2", "3"]);
    let tags = current
        .schema()
        .field_with_name("tags")
        .unwrap()
        .data_type()
        .clone();
    assert!(
        matches!(&tags, DataType::Struct(fields) if matches!(fields[0].data_type(), DataType::List(_))),
        "{tags}"
    );
    assert_eq!(current.column_by_name("tags").unwrap().null_count(), 1);

    world.write("c.jsonl", b"{\"id\":4}\n5\n");
    let error = world.load(&tickets).unwrap_err();
    assert_eq!(error.code(), Some("MG-0417"));
    assert!(error.to_string().contains("c.jsonl"));
}

/// MG-REQ-0454.3 and .4: Parquet by its footer, an encrypted Parquet file refused; CSV and
/// JSON files ending in `.gz` or `.zst` decompressed.
fn parquet_and_compression() {
    let mut world = World::new("parquet");
    let location = world.location();
    let at = |name: &str| location.join(name).to_string_lossy().into_owned();
    world.duckdb(&format!(
        "COPY (SELECT 1::INTEGER AS id, 'x' AS name) TO '{}' (FORMAT parquet)",
        at("a.parquet")
    ));
    let events = source(json!({ "path": "*.parquet", "format": "parquet", "key": "id" }));
    // Only the columns the project uses are read, the key with them.
    let used = ["name".to_owned()];
    world.duckdb(&format!(
        "COPY (SELECT 1::INTEGER AS id, 'x' AS name, 9 AS unused) TO '{}' (FORMAT parquet)",
        at("p.parquet")
    ));
    world
        .load_projected(&RealFileSystem, &events, None, Some(&used))
        .unwrap();
    let schema = world.current().schema();
    assert!(schema.field_with_name("id").is_ok());
    assert!(schema.field_with_name("unused").is_err());
    // Key 1 is in both files: the row of `p.parquet`, read last, is current.
    assert_eq!(
        column(&world.current(), "_source_file"),
        [Some("p.parquet".into())]
    );
    world.duckdb(&format!(
        "SET force_mbedtls_unsafe = 'true'; PRAGMA add_parquet_key('k', '0123456789112345'); \
         COPY (SELECT 2::INTEGER AS id, 'y' AS name) TO '{}' \
         (FORMAT parquet, ENCRYPTION_CONFIG {{footer_key: 'k'}})",
        at("b.parquet")
    ));
    let error = world.load(&events).unwrap_err();
    assert_eq!(error.code(), Some("MG-0418"));
    assert!(error.to_string().contains("b.parquet"));

    let mut world = World::new("compressed");
    let location = world.location();
    let at = |name: &str| location.join(name).to_string_lossy().into_owned();
    world.duckdb(&format!(
        "COPY (SELECT 1 AS id) TO '{}' (FORMAT csv, COMPRESSION gzip); \
         COPY (SELECT 2 AS id) TO '{}' (FORMAT csv, COMPRESSION zstd); \
         COPY (SELECT 3 AS id) TO '{}' (FORMAT json, COMPRESSION gzip)",
        at("a.csv.gz"),
        at("b.csv.zst"),
        at("c.json.gz")
    ));
    world
        .load(&source(json!({ "path": "*.csv.*", "format": "csv" })))
        .unwrap();
    assert_eq!(sorted(&world.current(), "id"), ["1", "2"]);
    let mut world_json = World::new("compressed-json");
    let bytes = RealFileSystem.read(&location.join("c.json.gz")).unwrap();
    RealFileSystem
        .write(&world_json.location().join("c.json.gz"), &bytes)
        .unwrap();
    world_json
        .load(&source(json!({ "path": "*.json.gz", "format": "json" })))
        .unwrap();
    assert_eq!(sorted(&world_json.current(), "id"), ["3"]);
}

/// MG-REQ-0454.5: an empty file, or a CSV file with a header and no rows, gives zero rows and
/// no column.
fn empty_files_give_nothing() {
    let mut world = World::new("empty");
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.write("a.csv", b"");
    world.write("b.csv", b"id,name\n");
    world.write("c.csv", b"amount\n5\n");
    let outcome = world.load(&orders).unwrap();
    assert_eq!(outcome.rows, 1);
    let names: Vec<String> = world
        .current()
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .filter(|name| !name.starts_with('_'))
        .collect();
    assert_eq!(names, ["amount"]);
    assert!(outcome.missing_columns.is_empty());
}
