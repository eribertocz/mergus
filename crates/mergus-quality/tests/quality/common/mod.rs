//! A real in-memory DuckDB and the declaration of a table for the tests.

use std::collections::BTreeMap;
use std::path::Path;

use arrow::array::{Array, Int64Array};
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, FileSystem, SqlText, SqlValue};
use mergus_project::{Declaration, Effective, ModelOptions, Origin, Setting, read_declarations};
use mergus_quality::{QualityQuery, Test, read_checks};
use mergus_sim::SimFileSystem;
use serde_json::Value;

/// A table that someone else fills.
const CUSTOMERS: &str = "pauta: 1\nname: raw.customers\nexternal: true\n\
                         columns: {id: int64, country: string}\n";

/// The declaration of `gold.orders` with the columns `columns`, each on a line from the fifth, and
/// then `more`. Its project has `raw.customers` too, and the files `code` in its folder.
#[cfg(test)]
pub fn orders(columns: &[&str], more: &str, code: &[(&str, &str)]) -> Declaration {
    let columns: String = columns.iter().map(|it| format!("  {it}\n")).collect();
    let orders = format!(
        "pauta: 1\nname: gold.orders\ncode: {{duckdb: orders.sql}}\ncolumns:\n{columns}{more}"
    );
    let files = SimFileSystem::new();
    let root = Path::new("/shop");
    files.create_dir_all(root).unwrap();
    let written = [
        ("orders.model.yaml", orders.as_str()),
        ("orders.sql", "SELECT 1"),
        ("customers.model.yaml", CUSTOMERS),
    ];
    for (name, text) in written.iter().chain(code) {
        files.write(&root.join(name), text.as_bytes()).unwrap();
    }
    let (declarations, faults) = read_declarations(&files, root, "", &[""]).unwrap();
    assert!(faults.is_empty(), "{orders}\n{faults:?}");
    let mut declarations = declarations.into_iter();
    declarations.find(|it| it.name == "gold.orders").unwrap()
}

/// The options of `gold.orders` whose `mergus.toml` watches `warnings`, each on a line of its own.
#[cfg(test)]
pub fn watching(warnings: &[Value]) -> ModelOptions {
    let settings = warnings.iter().enumerate().map(|(line, value)| Setting {
        value: value.clone(),
        origin: Origin::File {
            path: "code/models/mergus.toml".to_owned(),
            line: line + 1,
        },
    });
    ModelOptions {
        name: "gold.orders".to_owned(),
        path: "code/models/orders.sql".to_owned(),
        options: BTreeMap::from([("warnings".to_owned(), Effective::List(settings.collect()))]),
    }
}

/// The checks of `declaration`, whose `mergus.toml` watches `warnings`.
#[cfg(test)]
pub fn tests(declaration: &Declaration, warnings: &[Value]) -> Vec<Test> {
    let entries = read_checks(declaration, &watching(warnings)).unwrap();
    entries.into_iter().map(|entry| entry.check.test).collect()
}

/// An in-memory connection where `setup` ran.
#[cfg(test)]
pub fn connection(setup: &str) -> Box<dyn DatabaseConnection> {
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("quality-cache");
    let database = RealDatabase::new(&cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for statement in setup.split(';').filter(|text| !text.trim().is_empty()) {
        connection
            .execute(&SqlText::external(statement), &[])
            .unwrap();
    }
    connection
}

/// Runs `query` with `values` and returns its one row: the counts, then `checked_rows`.
#[cfg(test)]
pub fn counts(
    connection: &mut Box<dyn DatabaseConnection>,
    query: &QualityQuery,
    values: &[SqlValue],
) -> Vec<i64> {
    let batches = connection.query_arrow(&query.sql, values).unwrap();
    assert_eq!(batches.len(), 1, "{}", query.sql);
    let batch = &batches[0];
    assert_eq!(batch.num_rows(), 1);
    let names: Vec<String> = batch
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect();
    assert_eq!(names, query.columns);
    assert_eq!(names.last().map(String::as_str), Some("checked_rows"));
    batch
        .columns()
        .iter()
        .map(|column| {
            let column = column.as_any().downcast_ref::<Int64Array>().unwrap();
            assert!(!column.is_null(0));
            column.value(0)
        })
        .collect()
}
