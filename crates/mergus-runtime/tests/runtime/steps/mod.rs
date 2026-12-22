//! The steps of a model: what they are (MG-REQ-0671 to MG-REQ-0676), the form of their file
//! (MG-REQ-0677, MG-REQ-0678) and the operations on them (MG-REQ-0377), on DuckDB's parser.

#![cfg(test)]

mod edit;
mod form;
mod hidden;
mod model;
mod python;

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::{KnownTables, ProjectError, check_sql, read_configuration, read_layout};
use mergus_sim::SimFileSystem;

/// The root of every project of these tests.
pub const ROOT: &str = "/project";

/// The model under test.
pub const PATH: &str = "models/marts/fact_sales.sql";

/// A project with the models `fact_sales` holding `text`, `stg_orders` and `dim_store`, the
/// source `erp` with the tables `sales` and `stores`, and the seed `countries`.
pub fn project(text: &str) -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, text) in [
        (
            "project.toml",
            "name = \"sales\"\n[seeds.countries.columns]\nid = \"BIGINT\"\n",
        ),
        ("seeds/countries.csv", "id\n1\n"),
        (
            "sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\n\
             connection = { secret = \"erp\" }\n[tables.sales]\n[tables.stores]\n",
        ),
        ("models/staging/stg_orders.sql", "SELECT 1 AS id\n"),
        ("models/marts/dim_store.sql", "SELECT 1 AS id\n"),
        (PATH, text),
    ] {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

/// The errors of the model `fact_sales` holding `text`.
pub fn errors(text: &str) -> Vec<ProjectError> {
    let (files, root) = (project(text), Path::new(ROOT));
    let layout = read_layout(&files, root).unwrap();
    let configuration = read_configuration(&files, root).unwrap();
    let known = KnownTables::new(&layout, &configuration);
    check_sql(PATH, text.as_bytes(), &known, &RealSqlParser::new()).unwrap()
}

/// The code, the line and the message of each error of `text`.
pub fn found(text: &str) -> Vec<(&'static str, Option<usize>, String)> {
    let errors = errors(text);
    let shown = errors.iter();
    shown
        .map(|error| (error.code(), error.line(), error.to_string()))
        .collect()
}

/// Asserts that `text` has exactly one error, `code` at `line`, whose message holds `says`.
pub fn assert_error(text: &str, code: &str, line: usize, says: &str) {
    let found = found(text);
    assert_eq!(found.len(), 1, "{text}\n{found:#?}");
    let (given, at, message) = &found[0];
    assert_eq!((*given, *at), (code, Some(line)), "{text}\n{message}");
    assert!(message.contains(PATH), "{message}");
    assert!(message.contains(says), "{message}\nlacks {says}");
}
