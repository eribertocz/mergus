//! MG-REQ-0806.2: the patterns of `not_null` against the `GLOB` of a real DuckDB.

use arrow::array::BooleanArray;
use mergus_ports::{DatabaseConnection, SqlValue, sql};
use mergus_quality::matches_column;
use proptest::prelude::*;

use crate::common;

/// Whether DuckDB's `GLOB` matches `name`, without case; `None` when it refuses the pattern.
#[cfg(test)]
fn duckdb(connection: &mut Box<dyn DatabaseConnection>, pattern: &str, name: &str) -> Option<bool> {
    let sql = sql!("SELECT CAST(? AS VARCHAR) GLOB CAST(? AS VARCHAR) AS found");
    let lower = |text: &str| SqlValue::Text(text.to_ascii_lowercase());
    let batches = connection
        .query_arrow(&sql, &[lower(name), lower(pattern)])
        .ok()?;
    let found = batches[0].column(0).as_any().downcast_ref::<BooleanArray>();
    found.map(|found| found.value(0))
}

#[test]
fn mg_req_0806_2_patterns_match_as_duckdb() {
    let mut connection = common::connection("");
    let names = [
        "id", "ID", "order_id", "a-b", "a]b", "a", "", "[x", "año", "a*b", "a\\b",
    ];
    let patterns = [
        "*", "*_id", "ID", "?", "??", "[a-c]", "[!a-c]*", "[]]", "a[]]b", "a[a-]b", "a\\*b", "[a",
        "[", "a[!]", "**", "", "a?o", "a??o", "[!]", "[!!]", "\\", "a[-x]b", "[z-a]", "[a-",
        "*[0-9]",
    ];
    for pattern in patterns {
        for name in names {
            let found = matches_column(pattern, name);
            let expected = duckdb(&mut connection, pattern, name).unwrap_or(false);
            assert_eq!(found, expected, "{pattern:?} on {name:?}");
        }
    }
    let connection = std::cell::RefCell::new(connection);
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let cases = (r"[\[\]a-c!*?\\-]{0,6}", r"[\[\]a-c!*\\-]{0,5}");
    runner
        .run(&cases, |(pattern, name)| {
            let expected = duckdb(&mut connection.borrow_mut(), &pattern, &name).unwrap_or(false);
            prop_assert_eq!(matches_column(&pattern, &name), expected);
            Ok(())
        })
        .unwrap();
}
