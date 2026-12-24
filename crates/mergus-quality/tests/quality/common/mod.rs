//! A real in-memory DuckDB and a real SQL parser for the tests.

// Each test crate uses only some of these helpers.
#![allow(
    dead_code,
    reason = "each test crate that includes this module uses only some helpers"
)]

use std::collections::BTreeSet;

use arrow::array::{Array, Int64Array};
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, SqlText, SqlValue};
use mergus_quality::{Check, CheckContext, CheckError, QualityQuery, Test, parse_check};

/// The models of the test project.
#[cfg(test)]
pub fn models() -> BTreeSet<String> {
    ["customers", "orders"].map(str::to_owned).into()
}

/// Parses `entry` with DuckDB's parser and the models of [`models`].
#[cfg(test)]
pub fn parse(entry: &str) -> Result<Check, CheckError> {
    let parser = RealSqlParser::new();
    let models = models();
    let context = CheckContext {
        parser: &parser,
        models: &models,
    };
    parse_check(entry, &context).unwrap()
}

/// The test of a valid `entry`.
#[cfg(test)]
pub fn test(entry: &str) -> Test {
    parse(entry).unwrap().test
}

/// An in-memory connection where `setup` ran.
#[cfg(test)]
pub fn connection(setup: &str) -> Box<dyn DatabaseConnection> {
    let cache = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("quality-cache");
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
