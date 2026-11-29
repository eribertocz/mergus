//! MG-REQ-0812: all tests of a table are compiled into one query that reads the data once
//! and counts the violations of each test.

mod common;

use arrow::array::{Array, StringArray};
use mergus_quality::{Relation, Scope, Test, compile, parse_check};

const SETUP: &str = "
CREATE TABLE customers (id INTEGER);
INSERT INTO customers VALUES (10), (11), (11);
CREATE TABLE orders (id INTEGER, customer_id INTEGER, status VARCHAR, amount INTEGER,
    loaded_at TIMESTAMP);
INSERT INTO orders VALUES
    (1, 10, 'open', 5, TIMESTAMP '2026-11-28 12:00:00'),
    (2, NULL, 'open', 50, TIMESTAMP '2026-11-27 12:00:00'),
    (2, 11, 'weird', 95, TIMESTAMP '2026-11-26 12:00:00'),
    (NULL, 99, 'closed', -1, TIMESTAMP '2026-11-25 12:00:00'),
    (5, 10, NULL, 200, TIMESTAMP '2026-11-24 12:00:00');
";

/// 2026-11-29 and 2026-12-01, in days since 1970-01-01.
const RUN_DATE: i32 = 20_786;
const LATE_RUN_DATE: i32 = 20_788;

const CHECKS: [&str; 9] = [
    "not_null(id, *_id)",
    "unique(id)",
    "accepted_values(status, ['open', 'closed'])",
    "range(amount, min=0, max=100)",
    "relationship(customer_id, customers.id)",
    "expr('amount < 90 OR status = ''closed''')",
    "row_count_change(max=10%)",
    "freshness(loaded_at, max=1d)",
    "warn not_null(status)",
];

#[cfg(test)]
fn tests() -> Vec<Test> {
    CHECKS
        .iter()
        .map(|entry| parse_check(entry).unwrap().test)
        .collect()
}

#[cfg(test)]
fn columns() -> Vec<String> {
    ["id", "customer_id", "status", "amount", "loaded_at"]
        .map(str::to_owned)
        .to_vec()
}

#[test]
fn mg_req_0812_single_pass_per_table() {
    let name = ["main".to_owned(), "orders".to_owned()];
    let columns = columns();
    let relation = Relation {
        name: &name,
        columns: &columns,
    };
    let query = compile(&relation, &tests(), &Scope::Full).unwrap();
    assert_eq!(query.sql.matches("\"orders\"").count(), 1, "{}", query.sql);
    assert!(
        !query.sql.contains("'open'"),
        "values are bound: {}",
        query.sql
    );
    let mut connection = common::connection(SETUP);
    let counts = common::counts(&mut connection, &query, &query.bind(RUN_DATE, Some(4)));
    assert_eq!(counts, [2, 2, 1, 2, 1, 2, 1, 0, 1]);
    let counts = common::counts(&mut connection, &query, &query.bind(LATE_RUN_DATE, Some(5)));
    assert_eq!(counts[6..8], [0, 1]);
    let counts = common::counts(&mut connection, &query, &query.bind(RUN_DATE, None));
    assert_eq!(counts[6], 0);
    // The plan scans `orders` once, and `customers` once for the relationship.
    let plan = explain(&mut connection, &query.sql, &query.bind(RUN_DATE, Some(4)));
    assert_eq!(plan.matches("orders").count(), 1, "{plan}");
    assert_eq!(plan.matches("customers").count(), 1, "{plan}");
    assert_eq!(compile(&relation, &[], &Scope::Full), None);
}

#[cfg(test)]
fn explain(
    connection: &mut Box<dyn mergus_ports::DatabaseConnection>,
    sql: &str,
    values: &[mergus_ports::SqlValue],
) -> String {
    let mut statement = String::from("EXPLAIN ");
    statement.push_str(sql);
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
