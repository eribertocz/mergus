//! Tests of the real `SqlParser` (MG-REQ-0193): it gives the trees recorded in
//! `crates/mergus-project/tests/sql/queries.json`, which the simulated parser replays, and executes nothing.

use std::path::Path;
use std::sync::Arc;

use mergus_ports::real::{RealFileSystem, RealSqlParser};
use mergus_ports::{FileSystem, SqlParser};
use serde_json::Value;

/// Every recorded text with its tree.
#[cfg(test)]
fn recorded() -> Vec<(String, Value)> {
    let recorded = include_str!("../../../mergus-project/tests/sql/queries.json");
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    let texts = ["cases", "read_as"].map(|key| recorded[key].as_array().unwrap().iter());
    texts
        .into_iter()
        .flatten()
        .map(|it| (it["sql"].as_str().unwrap().to_owned(), it["tree"].clone()))
        .collect()
}

/// The lists that DuckDB keeps in a hash table, so that their order depends on the system.
const UNORDERED: [&str; 5] = [
    "exclude_list",
    "named_param_map",
    "qualified_exclude_list",
    "rename_list",
    "replace_list",
];

/// The JSON value of `tree`, its [`UNORDERED`] lists sorted. Trees are compared as values: DuckDB
/// orders the keys of an error object differently on Windows, and `mergus-project` reads the tree
/// as JSON.
fn json(tree: &str) -> serde_json::Result<Value> {
    let mut tree = serde_json::from_str(tree)?;
    sort_unordered(&mut tree);
    Ok(tree)
}

/// Sorts the [`UNORDERED`] lists of `value`, at every depth.
fn sort_unordered(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(sort_unordered),
        Value::Object(members) => {
            for (name, member) in members {
                sort_unordered(member);
                if let Value::Array(items) = member
                    && UNORDERED.contains(&name.as_str())
                {
                    items.sort_by_cached_key(Value::to_string);
                }
            }
        }
        _ => {}
    }
}

#[test]
fn mg_req_0193_sql_parsed_without_execution() {
    let parser = RealSqlParser::new();
    for (sql, mut tree) in recorded() {
        sort_unordered(&mut tree);
        assert_eq!(json(&parser.parse(&sql).unwrap()).unwrap(), tree, "{sql}");
    }

    // Integration tests run in the crate's directory: an executed `COPY` would create
    // `mg_req_0193_copy.csv` there.
    let out = Path::new("mg_req_0193_copy.csv");
    let files = RealFileSystem;
    if files.exists(out).unwrap() {
        files.remove_file(out).unwrap();
    }
    let tree = parser
        .parse("COPY (SELECT 1) TO 'mg_req_0193_copy.csv'")
        .unwrap();
    assert!(tree.contains("Only SELECT statements"), "{tree}");
    assert!(!files.exists(out).unwrap(), "the text was executed");
}

#[test]
fn real_sql_parser_is_shared_between_threads() {
    let parser = Arc::new(RealSqlParser::new());
    let (sql, mut tree) = recorded().remove(0);
    sort_unordered(&mut tree);
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let parser = Arc::clone(&parser);
            let sql = sql.clone();
            std::thread::spawn(move || parser.parse(&sql).unwrap())
        })
        .collect();
    for thread in threads {
        assert_eq!(json(&thread.join().unwrap()).unwrap(), tree);
    }
}
