//! MG-REQ-0457: the rows of a file in raw, and the current table defined by file.

#![cfg(test)]

use arrow::datatypes::DataType;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::json;

use crate::files::world::{World, column, sorted, source};

#[test]
fn mg_req_0457_file_rows_in_raw() {
    source_columns_and_files_without_key();
    keyed_files();
    vanished_files();
}

/// `_source_file` and `_source_row`; without `key`, the rows of the latest read of each file
/// (MG-REQ-0457.1); a changed file's earlier rows leave (MG-REQ-0457.3).
fn source_columns_and_files_without_key() {
    let mut world = World::new("rows");
    let orders = source(json!({ "path": "**/*.csv", "format": "csv" }));
    world.write("a.csv", b"id,amount\n1,10\n2,20\n");
    world.write("sub/b.csv", b"id,amount\n3,30\n");
    world.load(&orders).unwrap();
    source_columns(&world.current());
    world.write("a.csv", b"id,amount\n4,40\n");
    world.load(&orders).unwrap();
    assert_eq!(sorted(&world.current(), "id"), ["3", "4"]);
    assert_eq!(
        column(&world.changes(), "_deleted")
            .iter()
            .filter(|d| d.as_deref() == Some("true"))
            .count(),
        0
    );
}

#[cfg(test)]
/// The columns of a file table in raw, and `_source_file` and `_source_row` of `current`.
fn source_columns(current: &arrow::array::RecordBatch) {
    let schema = current.schema();
    assert_eq!(
        schema.field_with_name("_source_file").unwrap().data_type(),
        &DataType::Utf8
    );
    assert_eq!(
        schema.field_with_name("_source_row").unwrap().data_type(),
        &DataType::Int64
    );
    let names: Vec<&str> = schema
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .collect();
    assert_eq!(
        names,
        [
            "id",
            "amount",
            "_source_file",
            "_source_row",
            "_load_id",
            "_extracted_at",
            "_deleted",
            "_deleted_at"
        ]
    );
    let mut rows: Vec<(String, String)> = column(current, "_source_file")
        .into_iter()
        .zip(column(current, "_source_row"))
        .map(|(file, row)| (file.unwrap(), row.unwrap()))
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            ("a.csv".into(), "1".into()),
            ("a.csv".into(), "2".into()),
            ("sub/b.csv".into(), "1".into())
        ]
    );
}

/// With `key`: the row of the file read last wins, in path order; a key twice in one file
/// fails with `MG-0504`; a changed file's keys it lacks are deleted (MG-REQ-0457.2, .3).
fn keyed_files() {
    let mut world = World::new("keyed");
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    world.write("a.csv", b"id,amount\n1,10\n2,20\n");
    world.write("b.csv", b"id,amount\n2,21\n3,30\n");
    world.load(&orders).unwrap();
    let current = world.current();
    let mut pairs: Vec<(String, String)> = column(&current, "id")
        .into_iter()
        .zip(column(&current, "amount"))
        .map(|(id, amount)| (id.unwrap(), amount.unwrap()))
        .collect();
    pairs.sort();
    assert_eq!(
        pairs,
        [
            ("1".into(), "10".into()),
            ("2".into(), "21".into()),
            ("3".into(), "30".into())
        ]
    );

    world.write("a.csv", b"id,amount\n2,22\n");
    world.load(&orders).unwrap();
    // Key 1 came from `a.csv`, whose new content lacks it: deleted. Key 2 is now `a.csv`'s,
    // read last.
    assert_eq!(sorted(&world.current(), "amount"), ["22", "30"]);
    let changes = world.changes();
    let deleted: Vec<String> = column(&changes, "id")
        .into_iter()
        .zip(column(&changes, "_deleted"))
        .filter(|(_, deleted)| deleted.as_deref() == Some("true"))
        .map(|(id, _)| id.unwrap())
        .collect();
    assert_eq!(deleted, ["1"]);

    world.write("c.csv", b"id,amount\n5,50\n5,51\n");
    let before = world.current();
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0504"));
    assert!(error.to_string().contains("id = 5"));
    assert_eq!(world.current(), before);
    assert_eq!(
        column(&world.loads(), "result").last().unwrap().as_deref(),
        Some("failed")
    );
}

/// MG-REQ-0457.4: under `delete`, rows of a vanished file are marked deleted; under `keep`,
/// they stay current.
fn vanished_files() {
    for (vanished, left) in [("keep", vec!["1", "2"]), ("delete", vec!["2"])] {
        let mut world = World::new(&format!("vanished-{vanished}"));
        let orders = source(json!({ "path": "*.csv", "format": "csv", "vanished": vanished }));
        world.write("a.csv", b"id\n1\n");
        world.write("b.csv", b"id\n2\n");
        world.load(&orders).unwrap();
        RealFileSystem
            .remove_file(&world.location().join("a.csv"))
            .unwrap();
        world.load(&orders).unwrap();
        assert_eq!(sorted(&world.current(), "id"), left);
        let changes = world.changes();
        let deletes = column(&changes, "_deleted")
            .iter()
            .filter(|d| d.as_deref() == Some("true"))
            .count();
        assert_eq!(deletes, usize::from(vanished == "delete"));
    }
}
