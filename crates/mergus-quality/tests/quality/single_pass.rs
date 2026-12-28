//! MG-REQ-0812: all tests of a table are compiled into one query that reads the data once
//! and counts the violations of each test.

use crate::common;

use std::collections::BTreeMap;

use arrow::array::{Array, StringArray};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue, sql};
use mergus_quality::{CompileError, QualityQuery, Relation, Scope, Test, compile};
use serde_json::{Value, json};

const SETUP: &str = "
CREATE TABLE customers (id INTEGER);
INSERT INTO customers VALUES (10), (11), (11);
CREATE TABLE orders (id INTEGER, customer_id INTEGER, status VARCHAR, amount INTEGER,
    loaded_at TIMESTAMP, day DATE);
INSERT INTO orders VALUES
    (1, 10, 'open', 5, TIMESTAMP '2026-11-28 12:00:00', DATE '2026-11-29'),
    (2, NULL, 'open', 50, TIMESTAMP '2026-11-27 12:00:00', DATE '2026-11-27'),
    (2, 11, 'weird', 95, TIMESTAMP '2026-11-26 12:00:00', DATE '2026-11-26'),
    (NULL, 99, 'closed', -1, TIMESTAMP '2026-11-25 12:00:00', NULL),
    (5, 10, NULL, 200, TIMESTAMP '2026-11-24 12:00:00', DATE '2026-11-24');
";

/// Run start times, in microseconds since 1970-01-01 00:00:00 UTC.
const NOV_29_11H: i64 = 1_795_950_000_000_000;
const NOV_29_13H: i64 = 1_795_957_200_000_000;
const NOV_26_13H: i64 = 1_795_698_000_000_000;
const NOV_30_0H: i64 = 1_795_996_800_000_000;
const NOV_30_0H01: i64 = 1_795_996_860_000_000;

/// The tests of the table, in the order of the results.
#[cfg(test)]
fn checks() -> [Value; 12] {
    [
        json!({ "not_null": "*ID" }),
        json!({ "unique": "id" }),
        json!({ "accepted_values": { "status": ["open", "closed"] } }),
        common::expect("amount IS NULL OR amount BETWEEN 0 AND 100"),
        json!({ "relationship": { "customer_id": "customers.id" } }),
        common::expect("amount < 90 OR status = 'closed'"),
        json!({ "row_count_change": 10 }),
        json!({ "freshness": { "loaded_at": "1 day" } }),
        json!({ "not_null": "status" }),
        common::expect("loaded_at < $run_time AND CAST(loaded_at AS DATE) < $run_date"),
        json!({ "freshness": { "day": "1 day" } }),
        common::expect("amount < 150 -- a note"),
    ]
}

#[cfg(test)]
fn query() -> QualityQuery {
    let tests: Vec<Test> = checks().iter().map(common::test).collect();
    let name = ["main".to_owned(), "orders".to_owned()];
    let columns = ["id", "customer_id", "status", "amount", "loaded_at", "day"].map(str::to_owned);
    let references = BTreeMap::from([(
        "customers".to_owned(),
        vec!["main".to_owned(), "customers".to_owned()],
    )]);
    let relation = Relation {
        name: &name,
        columns: &columns,
        references: &references,
    };
    let query = compile(&relation, &tests, &Scope::Full).unwrap().unwrap();
    assert_eq!(compile(&relation, &[], &Scope::Full), Ok(None));
    let none = BTreeMap::new();
    let missing = Relation {
        references: &none,
        ..relation
    };
    let error = compile(&missing, &tests, &Scope::Full).unwrap_err();
    assert_eq!(
        error,
        CompileError::MissingReference {
            model: "customers".to_owned()
        }
    );
    query
}

#[test]
fn mg_req_0812_single_pass_per_table() {
    let query = query();
    assert_eq!(
        query.sql.as_str().matches("\"orders\"").count(),
        1,
        "{}",
        query.sql
    );
    for written in ["'open'", "$run_date", "$run_time"] {
        assert!(
            !query.sql.as_str().contains(written),
            "values are bound: {}",
            query.sql
        );
    }
    let mut connection = common::connection(SETUP);
    let mut run =
        |time, published| common::counts(&mut connection, &query, &query.bind(time, published));
    assert_eq!(
        run(NOV_29_11H, Some(4)),
        [2, 2, 1, 2, 1, 2, 1, 0, 1, 0, 0, 1, 5]
    );
    // The time of day decides `freshness`: the newest `loaded_at` is 2026-11-28 12:00.
    assert_eq!(run(NOV_29_13H, Some(5))[6..8], [0, 1]);
    assert_eq!(run(NOV_29_11H, None)[6], 0);
    // `$run_time` and `$run_date` are bound in `expect`: two rows are loaded after the run,
    // and one on the day of the run.
    assert_eq!(run(NOV_26_13H, Some(5))[9], 3);
    // A `DATE` is midnight UTC: the newest `day`, 2026-11-29, is one day old at midnight.
    assert_eq!(run(NOV_30_0H, Some(5))[10], 0);
    assert_eq!(run(NOV_30_0H01, Some(5))[10], 1);
    // The plan scans `orders` once, and `customers` once for the relationship.
    let plan = explain(
        &mut connection,
        &query.sql,
        &query.bind(NOV_29_11H, Some(4)),
    );
    assert_eq!(plan.matches("orders").count(), 1, "{plan}");
    assert_eq!(plan.matches("customers").count(), 1, "{plan}");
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
