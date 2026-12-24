//! Tests of the real `SqlParser` (MG-REQ-0193): it gives the trees recorded in
//! `crates/mergus-project/tests/sql/`, which the simulated parser replays, and executes nothing.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use mergus_ports::real::{RealFileSystem, RealSqlParser};
use mergus_ports::{FileSystem, SqlParser};
use serde_json::Value;

/// The name, the SQL text and the recorded tree of the fixture `name`.
macro_rules! fixture {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../../../mergus-project/tests/sql/", $name, ".sql")),
            include_str!(concat!(
                "../../../mergus-project/tests/sql/",
                $name,
                ".json"
            )),
        )
    };
}

/// Every recorded fixture.
const FIXTURES: &[(&str, &str, &str)] = &[
    fixture!("allowed_table_functions"),
    fixture!("attach"),
    fixture!("copy"),
    fixture!("create"),
    fixture!("cte_out_of_scope"),
    fixture!("cte_used_before_defined"),
    fixture!("currval"),
    fixture!("empty"),
    fixture!("file_name"),
    fixture!("function_in_subquery"),
    fixture!("getenv"),
    fixture!("glob"),
    fixture!("insert"),
    fixture!("install"),
    fixture!("load"),
    fixture!("misspelled"),
    fixture!("model"),
    fixture!("model_any_case"),
    fixture!("model_in_raw"),
    fixture!("nested_function"),
    fixture!("nextval"),
    fixture!("other_schema"),
    fixture!("pragma"),
    fixture!("query"),
    fixture!("read_csv"),
    fixture!("read_parquet"),
    fixture!("recursive_cte"),
    fixture!("seed"),
    fixture!("set"),
    fixture!("setseed"),
    fixture!("shadowing_cte"),
    fixture!("source_table"),
    fixture!("source_without_schema"),
    fixture!("syntax_error"),
    fixture!("two_statements"),
    fixture!("url"),
    fixture!("with_catalog"),
];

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
    for (name, sql, tree) in FIXTURES {
        assert_eq!(
            json(&parser.parse(sql).unwrap()).unwrap(),
            json(tree).unwrap(),
            "fixture `{name}`"
        );
    }

    // The texts of the tests of steps, each with its tree. The failure of a new text recorded as
    // `null` shows its tree.
    let trees = include_str!("../../../mergus-project/tests/sql/steps.json");
    let trees: BTreeMap<String, Value> = serde_json::from_str(trees).unwrap();
    for (sql, mut tree) in trees {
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
    let (_, sql, tree) = FIXTURES[0];
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let parser = Arc::clone(&parser);
            std::thread::spawn(move || parser.parse(sql).unwrap())
        })
        .collect();
    for thread in threads {
        assert_eq!(json(&thread.join().unwrap()).unwrap(), json(tree).unwrap());
    }
}
