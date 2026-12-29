//! The steps of a model: what they are (MG-REQ-0671 to MG-REQ-0676), the form of their file
//! (MG-REQ-0677, MG-REQ-0678) and the operations on them (MG-REQ-0377),
//! on the trees DuckDB's parser gave.

#![cfg(test)]

mod edit;
mod form;
mod hidden;
mod model;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use mergus_ports::FileSystem;
use mergus_project::{KnownTables, ProjectError, check_sql, read_configuration, read_layout};
use mergus_sim::{SimFileSystem, SimSqlParser};
use serde_json::Value;

/// The root of every project of these tests.
pub const ROOT: &str = "/project";

/// The model under test.
pub const PATH: &str = "code/models/marts/fact_sales.sql";

/// The parser of these tests: it knows the tree of every text of `sql/steps.json`, recorded from
/// the real one (MG-REQ-0193), so that no test of this crate links DuckDB.
pub static PARSER: LazyLock<SimSqlParser> = LazyLock::new(|| {
    let trees = include_str!("../../sql/steps.json");
    let trees: BTreeMap<String, Value> = serde_json::from_str(trees).unwrap();
    let parser = SimSqlParser::new();
    for (sql, tree) in trees {
        parser.record(sql, tree.to_string());
    }
    parser
});

/// A project with the models `fact_sales` holding `text`, `stg_orders` and `dim_store`, the
/// source `erp` with the tables `sales` and `stores`, and the seed `countries`.
pub fn project(text: &str) -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, text) in [
        (
            "code/project.toml",
            "name = \"sales\"\n[seeds.countries.columns]\nid = \"BIGINT\"\n",
        ),
        ("code/seeds/countries.csv", "id\n1\n"),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\n\
             connection = { secret = \"erp\" }\n[tables.sales]\n[tables.stores]\n",
        ),
        ("code/models/staging/stg_orders.sql", "SELECT 1 AS id\n"),
        ("code/models/marts/dim_store.sql", "SELECT 1 AS id\n"),
        (PATH, text),
    ] {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

/// The tables of [`project`].
pub fn known() -> KnownTables {
    let (files, root) = (project(""), Path::new(ROOT));
    let layout = read_layout(&files, root).unwrap();
    KnownTables::new(&layout, &read_configuration(&files, root).unwrap())
}

/// The errors of the model `fact_sales` holding `text`.
pub fn errors(text: &str) -> Vec<ProjectError> {
    check_sql(PATH, text.as_bytes(), &known(), &*PARSER).unwrap()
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
