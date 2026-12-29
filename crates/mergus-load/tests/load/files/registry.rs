//! MG-REQ-0458: the file registry, `mergus.load_files`.

#![cfg(test)]

use arrow::datatypes::{DataType, TimeUnit};
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::json;

use crate::files::world::{World, column, source, statuses};

#[test]
fn mg_req_0458_file_registry() {
    let mut world = World::new("registry");
    let orders = source(json!({
        "path": "**/*.csv", "format": "csv", "vanished": "delete", "delimiter": ",",
    }));
    let bytes = b"id,amount\n1,10\n2,20\n";
    world.write("in/a.csv", bytes);
    world.write("b.csv", b"id,amount\n3,30\n");
    let first = world.load(&orders).unwrap();
    columns_and_types(&world);
    first_values(&world, &first, bytes);
    later_rows(&mut world, &orders, bytes);
}

#[cfg(test)]
/// The columns of `mergus.load_files` and their types.
fn columns_and_types(world: &World) {
    let files = world.load_files();
    let schema = files.schema();
    let types: Vec<(String, DataType)> = schema
        .fields()
        .iter()
        .map(|field| (field.name().clone(), field.data_type().clone()))
        .collect();
    let utc = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    let text = |name: &str| (name.to_owned(), DataType::Utf8);
    let number = |name: &str| (name.to_owned(), DataType::Int64);
    assert_eq!(
        types,
        [
            text("load_id"),
            text("connection"),
            text("table"),
            text("path"),
            number("size_bytes"),
            number("rows"),
            ("modified_at".to_owned(), utc),
            text("sha256"),
            text("status"),
            text("duplicate_of"),
            text("dialect"),
        ]
    );
}

#[cfg(test)]
/// The values of the row of `in/a.csv`, read by the first load.
fn first_values(world: &World, first: &mergus_load::FileOutcome, bytes: &[u8]) {
    let files = world.load_files();
    let row = column(&files, "path")
        .iter()
        .position(|path| path.as_deref() == Some("in/a.csv"))
        .unwrap();
    let value = |name: &str| column(&files, name)[row].clone();
    assert_eq!(value("load_id"), Some(first.load_id.clone()));
    assert_eq!(
        (value("connection"), value("table")),
        (Some("exports".into()), Some("orders".into()))
    );
    assert_eq!(value("size_bytes"), Some(bytes.len().to_string()));
    assert_eq!(value("rows"), Some("2".into()));
    let hash = mergus_contracts::hash::sha256_hex(bytes);
    assert_eq!(value("sha256"), Some(hash));
    assert_eq!(value("status"), Some("read".into()));
    assert_eq!(value("duplicate_of"), None);
    let dialect: serde_json::Value = serde_json::from_str(&value("dialect").unwrap()).unwrap();
    assert_eq!(
        (&dialect["delimiter"], &dialect["header"]),
        (&json!(","), &json!(true))
    );
    let keys: Vec<&String> = dialect.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["delimiter", "encoding", "escape", "header", "quote"]);
    let record = first
        .files
        .iter()
        .find(|file| file.path == "in/a.csv")
        .unwrap();
    assert_eq!(record.modified_at, world.modified("in/a.csv"));
}

#[cfg(test)]
/// Unchanged, vanished and duplicate files, and the rows of a failed load.
fn later_rows(world: &mut World, orders: &mergus_project::Source, bytes: &[u8]) {
    // An unchanged file has no row; a vanished one has no hash; a duplicate names its
    // original.
    RealFileSystem
        .remove_file(&world.location().join("b.csv"))
        .unwrap();
    world.write("c.csv", bytes);
    let second = world.load(orders).unwrap();
    assert_eq!(
        statuses(world, &second.load_id),
        ["b.csv vanished 0", "c.csv duplicate 0"]
    );
    let files = world.load_files();
    let vanished = column(&files, "path")
        .iter()
        .rposition(|path| path.as_deref() == Some("b.csv"))
        .unwrap();
    assert_eq!(column(&files, "sha256")[vanished], None);

    // The rows of a load that is not `ok` are ignored: a failed load writes none.
    world.write("d.csv", b"id,amount\n4,40\n5,50,x\n");
    let count = world.load_files().num_rows();
    assert!(world.load(orders).is_err());
    assert_eq!(world.load_files().num_rows(), count);
}
