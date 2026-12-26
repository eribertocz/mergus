//! Loads of Excel files, and of CSV files read in the forms of their table, into raw, through
//! the real DuckDB and stores in memory (MG-REQ-0461 to MG-REQ-0464). The workbooks are those
//! that `mergus-source` tests, saved by Excel, LibreOffice and openpyxl.

#![cfg(test)]

mod cells;
mod files;
mod folder;
mod header;
mod sheets;

#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;

use mergus_load::{FileLoadError, FileOutcome};
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_project::Source;
use serde_json::{Value, json};

use files::world::{World, column, source};

/// A new world with each test workbook of `books` at its path: `(path, workbook)`.
fn world(name: &str, books: &[(&str, &str)]) -> World {
    let world = World::new(name);
    for (path, workbook) in books {
        put(&world, path, workbook);
    }
    world
}

/// Writes the test workbook `workbook` at `path`.
fn put(world: &World, path: &str, workbook: &str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let books = root.join("../mergus-source/tests/source/excel/workbooks");
    world.write(path, &RealFileSystem.read(&books.join(workbook)).unwrap());
}

/// The source whose table `orders` reads every workbook, with the keys `more`.
fn excel(more: Value) -> Source {
    let mut table = json!({ "path": "**/*.xls*", "format": "excel" });
    let keys = table.as_object_mut().unwrap();
    keys.extend(more.as_object().unwrap().clone());
    source(table)
}

/// The rows of raw: the values of `columns`, between `|`, sorted; nothing for NULL.
fn rows(world: &World, columns: &[&str]) -> Vec<String> {
    let current = world.current();
    let values: Vec<Vec<Option<String>>> =
        columns.iter().map(|name| column(&current, name)).collect();
    let mut rows: Vec<String> = (0..current.num_rows())
        .map(|row| {
            let row = values.iter().map(|column| column[row].clone());
            row.map(Option::unwrap_or_default)
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect();
    rows.sort();
    rows
}

/// The type of the column `name` of raw, as Arrow names it.
fn data_type(world: &World, name: &str) -> String {
    let schema = world.current().schema();
    schema
        .field_with_name(name)
        .unwrap()
        .data_type()
        .to_string()
}

/// The code and the message of a load that failed, which committed nothing.
fn failed(world: &World, load: Result<FileOutcome, FileLoadError>) -> (String, String) {
    let error = load.err().unwrap();
    assert_eq!(world.raw.commits(), 0);
    (error.code().unwrap().to_owned(), error.to_string())
}
