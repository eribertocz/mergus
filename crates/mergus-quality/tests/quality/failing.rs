//! The keys and the rows that fail a test (MG-REQ-0815.3, MG-REQ-0816).

use std::collections::BTreeMap;

use arrow::array::{Array, AsArray};
use mergus_quality::{QualityQuery, Relation, compile_examples, compile_sample};
use serde_json::json;

use crate::common;

const SETUP: &str = "
CREATE TABLE orders (id BIGINT, line VARCHAR, amount BIGINT);
INSERT INTO orders VALUES (3, 'a', -1), (1, NULL, -5), (2, 'b', 7), (1, 'c', NULL), (3, 'a', -2);
";

/// The rows of `query` on [`SETUP`], each value as text and `-` for a null.
#[cfg(test)]
fn rows(query: &QualityQuery) -> Vec<String> {
    let mut connection = common::connection(SETUP);
    let batches = connection
        .query_arrow(&query.sql, &query.bind(0, None))
        .unwrap();
    let mut rows = Vec::new();
    for batch in &batches {
        let names: Vec<String> = batch
            .schema()
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect();
        assert_eq!(names, query.columns);
        for row in 0..batch.num_rows() {
            let value = |column: &dyn Array| {
                let column = column.as_string::<i32>();
                if column.is_null(row) {
                    "-".to_owned()
                } else {
                    column.value(row).to_owned()
                }
            };
            let values: Vec<String> = batch.columns().iter().map(|column| value(column)).collect();
            rows.push(values.join("|"));
        }
    }
    rows
}

#[test]
fn mg_req_0815_3_mg_req_0816_failing_keys_and_rows() {
    let name = ["main".to_owned(), "orders".to_owned()];
    let columns = ["id", "line", "amount"].map(str::to_owned);
    let references = BTreeMap::new();
    let relation = Relation {
        name: &name,
        columns: &columns,
        references: &references,
    };
    let more = "checks: [{type: range, column: amount, min: 0}]\n";
    let declaration = common::orders(&["id: int64", "line: string", "amount: int64"], more, &[]);
    let tests = common::tests(&declaration, &[json!({ "row_count_change": 10 })]);
    let [range, whole] = &tests[..] else {
        panic!("{tests:?}");
    };
    let keys = |key: &[&str]| {
        let key: Vec<String> = key.iter().map(|&column| column.to_owned()).collect();
        let query = compile_examples(&relation, range, &key).unwrap();
        query.map(|query| rows(&query))
    };
    // Each key once: the value of one column, or all of them between parentheses.
    assert_eq!(keys(&["id"]).unwrap(), ["1", "3"]);
    assert_eq!(keys(&["id", "line"]).unwrap(), ["(1, NULL)", "(3, a)"]);
    assert_eq!(keys(&[]), None);
    let id = ["id".to_owned()];
    let sample = |test, limit| {
        let query = compile_sample(&relation, test, &id, limit).unwrap();
        query.map(|query| rows(&query))
    };
    assert_eq!(sample(range, 2).unwrap(), ["1|-|-5", "3|a|-2"]);
    assert_eq!(sample(range, 0), None);
    assert_eq!(sample(whole, 2), None);
    // A test of the whole table fails no row.
    assert_eq!(compile_examples(&relation, whole, &id), Ok(None));
}
