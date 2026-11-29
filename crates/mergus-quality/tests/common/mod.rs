//! A real in-memory DuckDB for the query tests.

use arrow::array::{Array, Int64Array};
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, SqlValue};
use mergus_quality::QualityQuery;

#[cfg(test)]
/// An in-memory connection where `setup` ran.
pub fn connection(setup: &str) -> Box<dyn DatabaseConnection> {
    let cache = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("quality-cache");
    let database = RealDatabase::new(&cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for statement in setup.split(';').filter(|text| !text.trim().is_empty()) {
        connection.execute(statement, &[]).unwrap();
    }
    connection
}

#[cfg(test)]
/// Runs `query` with `values` and returns its one row of counts.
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
