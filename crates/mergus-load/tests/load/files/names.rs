//! MG-REQ-0455: raw keeps the names of the file; `mergus.raw_columns` holds the name of each raw
//! column a load gives a name to.

#![cfg(test)]

use arrow::datatypes::DataType;
use mergus_load::FileLoadError;
use serde_json::json;

use crate::files::world::{World, column, source};

/// The names of the columns of the current table of `world`, without those Mergus adds.
fn raw_columns(world: &World) -> Vec<String> {
    world
        .current()
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .filter(|name| !name.starts_with('_'))
        .collect()
}

/// The rows of `mergus.raw_columns` of the load `load_id`, as `raw_name <- file_name`.
fn recorded(world: &World, load_id: &str) -> Vec<String> {
    let rows = world.store.latest("mergus.raw_columns");
    let ids = column(&rows, "load_id");
    let raw = column(&rows, "raw_name");
    let file = column(&rows, "file_name");
    (0..ids.len())
        .filter(|index| ids[*index].as_deref() == Some(load_id))
        .map(|index| {
            format!(
                "{} <- {}",
                raw[index].clone().unwrap(),
                file[index].clone().unwrap()
            )
        })
        .collect()
}

#[test]
fn mg_req_0455_raw_keeps_file_names() {
    let mut world = World::new("names");
    let orders = source(json!({ "path": "*.json", "format": "json" }));
    world.write(
        "a.json",
        "{\"ciudad.c\": 1, \"Ciudad Cliente\": \"ana\", \"ciudadCliente\": \"x\"}\n".as_bytes(),
    );
    let outcome = world.load(&orders).unwrap();
    assert_eq!(
        raw_columns(&world),
        ["ciudad.c", "Ciudad Cliente", "ciudadCliente"]
    );
    assert!(outcome.renumbered.is_empty());
    assert_eq!(
        recorded(&world, &outcome.load_id),
        [
            "ciudad.c <- ciudad.c",
            "Ciudad Cliente <- Ciudad Cliente",
            "ciudadCliente <- ciudadCliente",
        ]
    );
}

/// MG-REQ-0455.3 and .4: a name taken by a raw column holding another name is numbered and
/// reported; its name is recorded in `mergus.raw_columns`, and a later load lands the same
/// name in the same raw column.
#[test]
fn mg_req_0455_4_names_held_across_loads() {
    let mut world = World::new("held");
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.write("a.csv", b"id,Ciudad\n1,ana\n");
    let first = world.load(&orders).unwrap();
    assert_eq!(
        recorded(&world, &first.load_id),
        ["id <- id", "Ciudad <- Ciudad"]
    );
    world.write("b.csv", b"id,ciudad\n2,eva\n");
    let second = world.load(&orders).unwrap();
    assert_eq!(raw_columns(&world), ["id", "Ciudad", "ciudad_1"]);
    assert_eq!(
        second
            .renumbered
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["b.csv: ciudad is stored as ciudad_1, because Ciudad exists"]
    );
    assert_eq!(recorded(&world, &second.load_id), ["ciudad_1 <- ciudad"]);
    world.write("c.csv", b"id,ciudad,Ciudad\n3,luz,sol\n");
    let third = world.load(&orders).unwrap();
    assert!(third.renumbered.is_empty(), "{:?}", third.renumbered);
    assert!(recorded(&world, &third.load_id).is_empty());
    let current = world.current();
    let names: Vec<Option<String>> = column(&current, "ciudad_1");
    assert!(names.contains(&Some("luz".to_owned())));
    assert!(column(&current, "Ciudad").contains(&Some("sol".to_owned())));
}

/// MG-REQ-0455.2: a `rename` target equal to a raw column but for letter case is `MG-0419`.
#[test]
fn mg_req_0455_2_rename_case_refused() {
    let mut world = World::new("rename-case");
    world.write("a.csv", b"id,Ciudad\n1,ana\n");
    world
        .load(&source(json!({ "path": "*.csv", "format": "csv" })))
        .unwrap();
    world.write("b.csv", b"id,Cliente\n2,eva\n");
    let renamed = source(json!({
        "path": "*.csv", "format": "csv", "rename": { "Cliente": "ciudad" },
    }));
    let error = world.load(&renamed).unwrap_err();
    assert!(matches!(error, FileLoadError::Rename(_)), "{error}");
    assert_eq!(error.code(), Some("MG-0419"));
    let joined = source(json!({
        "path": "*.csv", "format": "csv", "rename": { "Cliente": "Ciudad" },
    }));
    world.load(&joined).unwrap();
    assert_eq!(raw_columns(&world), ["id", "Ciudad"]);
}

/// MG-REQ-0455.5: `key` and `columns` name raw columns as the file gives them.
#[test]
fn mg_req_0455_5_key_and_columns_take_raw_names() {
    let mut world = World::new("raw-options");
    let orders = source(json!({
        "path": "*.csv", "format": "csv", "key": "Order ID",
        "columns": { "Placed At": "VARCHAR" },
    }));
    world.write("a.csv", b"Order ID,Placed At\n1,2026-01-02\n");
    world.load(&orders).unwrap();
    world.write("b.csv", b"Order ID,Placed At\n1,2026-01-03\n");
    world.load(&orders).unwrap();
    let current = world.current();
    assert_eq!(current.num_rows(), 1);
    let placed = current
        .schema()
        .field_with_name("Placed At")
        .unwrap()
        .clone();
    assert_eq!(placed.data_type(), &DataType::Utf8);
    assert_eq!(
        column(&current, "Placed At"),
        [Some("2026-01-03".to_owned())]
    );
}

/// MG-REQ-0455.3: `Ciudad` and `ciudad` in one file give `Ciudad` and `ciudad_1`, with the
/// report line and the file's name recorded; an empty CSV name is `column<p>`.
#[test]
fn mg_req_0455_3_taken_in_one_file() {
    for (format, file) in [("csv", "a.csv"), ("json", "a.json")] {
        let mut world = World::new(&format!("taken-{format}"));
        if format == "csv" {
            world.write(file, b"Ciudad,ciudad,\nana,eva,x\n");
        } else {
            world.write(file, b"{\"Ciudad\": \"ana\", \"ciudad\": \"eva\"}\n");
        }
        let orders = source(json!({ "path": file, "format": format }));
        let outcome = world.load(&orders).unwrap();
        let mut expected = vec!["Ciudad".to_owned(), "ciudad_1".to_owned()];
        if format == "csv" {
            expected.push("column2".to_owned());
        }
        assert_eq!(raw_columns(&world), expected, "{format}");
        assert_eq!(
            outcome
                .renumbered
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            [format!(
                "{file}: ciudad is stored as ciudad_1, because Ciudad exists"
            )],
            "{format}"
        );
        let rows = recorded(&world, &outcome.load_id);
        assert_eq!(
            rows[..2],
            ["Ciudad <- Ciudad", "ciudad_1 <- ciudad"],
            "{format}"
        );
        assert_eq!(
            column(&world.current(), "ciudad_1"),
            [Some("eva".to_owned())]
        );
    }
    own_names_kept();
}

/// MG-REQ-0455.1: a name that only looks like one DuckDB renames is the file's own name.
fn own_names_kept() {
    // A Parquet file's names are read from its footer: `A_1` there is its own name, not a
    // name DuckDB gave `A`, so nothing is renumbered.
    let mut world = World::new("taken-parquet");
    world.duckdb(&[(
        "COPY (SELECT 1 AS a, {'x': 1, 'y': {'z': 2}} AS s, 2 AS \"A_1\") TO ? (FORMAT parquet)",
        Some("a.parquet"),
    )]);
    let orders = source(json!({ "path": "a.parquet", "format": "parquet" }));
    let outcome = world.load(&orders).unwrap();
    assert_eq!(raw_columns(&world), ["a", "s", "A_1"]);
    assert!(outcome.renumbered.is_empty());
    // Nor are the keys of a JSON file: `ciudad_1` there is its own name.
    let mut world = World::new("taken-json-keys");
    world.write("a.json", b"{\"Ciudad\": \"ana\", \"ciudad_1\": \"eva\"}\n");
    let orders = source(json!({ "path": "a.json", "format": "json" }));
    let outcome = world.load(&orders).unwrap();
    assert_eq!(raw_columns(&world), ["Ciudad", "ciudad_1"]);
    assert!(outcome.renumbered.is_empty());
    assert_eq!(
        recorded(&world, &outcome.load_id),
        ["Ciudad <- Ciudad", "ciudad_1 <- ciudad_1"]
    );
}
