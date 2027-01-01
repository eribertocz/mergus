//! MG-REQ-0812: all the checks of a table are compiled into one query that reads the data once
//! and counts the bad rows of each check.

use crate::common;

use std::collections::BTreeMap;

use arrow::array::{Array, StringArray};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue, sql};
use mergus_quality::{CompileError, QualityQuery, Relation, compile};
use serde_json::json;

const SETUP: &str = "
CREATE TABLE customers (id BIGINT);
INSERT INTO customers VALUES (10), (11), (11);
CREATE TABLE orders (id BIGINT, customer_id BIGINT, status VARCHAR, amount BIGINT,
    loaded_at TIMESTAMP, day DATE);
INSERT INTO orders VALUES
    (1, 10, 'open', 5, TIMESTAMP '2026-11-28 12:00:00', DATE '2026-11-29'),
    (2, NULL, 'open', 50, TIMESTAMP '2026-11-27 12:00:00', DATE '2026-11-27'),
    (2, 11, 'weird', 95, TIMESTAMP '2026-11-26 12:00:00', DATE '2026-11-26'),
    (NULL, 99, 'closed', -1, TIMESTAMP '2026-11-25 12:00:00', NULL),
    (5, 10, NULL, 200, TIMESTAMP '2026-11-24 12:00:00', DATE '2026-11-24');
";

const COLUMNS: [&str; 6] = [
    "id: int64",
    "customer_id: int64",
    "status: string",
    "amount: int64",
    "loaded_at: timestamp",
    "day: date",
];

const CHECKS: &str = "key: [id]
checks:
  - {type: allowed, column: status, values: [open, closed]}
  - {type: range, column: amount, min: 0, max: 100}
  - {type: reference, columns: [customer_id], to: {table: raw.customers, columns: [id]}}
  - {type: rows, min: 6}
";

/// Run start times, in microseconds since 1970-01-01 00:00:00 UTC.
const NOV_29_11H: i64 = 1_795_950_000_000_000;
const NOV_29_13H: i64 = 1_795_957_200_000_000;
const NOV_30_0H: i64 = 1_795_996_800_000_000;
const NOV_30_0H01: i64 = 1_795_996_860_000_000;

/// The query of the checks of the table, then of `more`.
#[cfg(test)]
fn query(more: &str, code: &[(&str, &str)]) -> QualityQuery {
    let declaration = common::orders(&COLUMNS, &format!("{CHECKS}{more}"), code);
    let watched = [
        json!({ "row_count_change": 10 }),
        json!({ "freshness": { "loaded_at": "1 day" } }),
        json!({ "freshness": { "day": "1 day" } }),
    ];
    let tests = common::tests(&declaration, &watched);
    let name = ["main".to_owned(), "orders".to_owned()];
    let columns = ["id", "customer_id", "status", "amount", "loaded_at", "day"].map(str::to_owned);
    let customers = vec!["main".to_owned(), "customers".to_owned()];
    let references = BTreeMap::from([("raw.customers".to_owned(), customers)]);
    let relation = Relation {
        name: &name,
        columns: &columns,
        references: &references,
    };
    let query = compile(&relation, &tests).unwrap().unwrap();
    assert_eq!(compile(&relation, &[]), Ok(None));
    let none = BTreeMap::new();
    let missing = Relation {
        references: &none,
        ..relation
    };
    let error = compile(&missing, &tests).unwrap_err();
    let table = "raw.customers".to_owned();
    assert_eq!(error, CompileError::MissingReference { table });
    assert!(error.to_string().contains("`raw.customers`"), "{error}");
    query
}

#[test]
fn mg_req_0812_single_pass_per_table() {
    let query = query("", &[]);
    for written in ["'open'", "100"] {
        let bound = !query.sql.as_str().replace("* 100.0", "").contains(written);
        assert!(bound, "values are bound: {}", query.sql);
    }
    let mut connection = common::connection(SETUP);
    let mut run =
        |time, published| common::counts(&mut connection, &query, &query.bind(time, published));
    // The key, its column, the four checks and the three that are watched, then the rows.
    assert_eq!(run(NOV_29_11H, Some(4)), [2, 1, 1, 2, 1, 1, 1, 0, 0, 5]);
    // The time of day decides `freshness`: the newest `loaded_at` is 2026-11-28 12:00.
    assert_eq!(run(NOV_29_13H, Some(5))[6..8], [0, 1]);
    assert_eq!(run(NOV_29_11H, None)[6], 0);
    // A `DATE` is midnight UTC: the newest `day`, 2026-11-29, is one day old at midnight.
    assert_eq!(run(NOV_30_0H, Some(5))[8], 0);
    assert_eq!(run(NOV_30_0H01, Some(5))[8], 1);
    // The plan scans `orders` once, and `customers` once for the reference.
    let plan = explain(
        &mut connection,
        &query.sql,
        &query.bind(NOV_29_11H, Some(4)),
    );
    assert_eq!(plan.matches("orders").count(), 1, "{plan}");
    assert_eq!(plan.matches("customers").count(), 1, "{plan}");
}

/// Each check that is a query reads the table once more, in the same query.
#[test]
fn mg_req_0812_a_query_of_a_person_reads_the_table_by_itself() {
    let more = "  - {type: query, name: big, code: {duckdb: big.sql}}\n";
    let query = query(
        more,
        &[("big.sql", "SELECT * FROM result WHERE amount > 50")],
    );
    let mut connection = common::connection(SETUP);
    let values = query.bind(NOV_29_11H, Some(4));
    let counts = common::counts(&mut connection, &query, &values);
    assert_eq!(counts, [2, 1, 1, 2, 1, 1, 2, 1, 0, 0, 5]);
    let plan = explain(&mut connection, &query.sql, &values);
    assert_eq!(plan.matches("orders").count(), 2, "{plan}");
}

#[cfg(test)]
fn explain(
    connection: &mut Box<dyn DatabaseConnection>,
    sql: &SqlText,
    values: &[SqlValue],
) -> String {
    let statement = sql!("EXPLAIN {sql}", sql);
    let batches = connection.query_arrow(&statement, values).unwrap();
    let mut plan = String::new();
    for batch in batches {
        for column in batch.columns() {
            let text = column.as_any().downcast_ref::<StringArray>().unwrap();
            for row in 0..text.len() {
                plan.push_str(text.value(row));
                plan.push('\n');
            }
        }
    }
    plan
}
