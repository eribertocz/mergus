//! MG-REQ-0814: for incremental models, row-level tests evaluate only the changed periods;
//! `unique` and `relationship` compare the new rows with the existing ones.

mod common;

use mergus_ports::SqlValue;
use mergus_quality::{Relation, Scope, Test, compile, parse_check};

const SETUP: &str = "
CREATE TABLE customers (id INTEGER);
INSERT INTO customers VALUES (10), (11);
CREATE TABLE orders (day DATE, id INTEGER, customer_id INTEGER, amount INTEGER);
INSERT INTO orders VALUES
    (DATE '2026-11-27', NULL, 99, -5),
    (DATE '2026-11-27', 1, 10, 5),
    (DATE '2026-11-27', 1, 10, 5),
    (DATE '2026-11-27', 2, 11, 5),
    (DATE '2026-11-28', 2, 10, 5),
    (DATE '2026-11-28', 3, 11, -1),
    (DATE '2026-11-28', NULL, 12, 7),
    (DATE '2026-11-29', 4, 98, 5);
";

/// 2026-11-28, 2026-11-29 and 2026-11-30, in days since 1970-01-01.
const NOV_28: i32 = 20_785;
const NOV_29: i32 = 20_786;
const NOV_30: i32 = 20_787;

const CHECKS: [&str; 5] = [
    "not_null(id)",
    "unique(id)",
    "relationship(customer_id, customers.id)",
    "range(amount, min=0)",
    "row_count_change(max=50)",
];

#[cfg(test)]
fn tests() -> Vec<Test> {
    CHECKS
        .iter()
        .map(|entry| parse_check(entry).unwrap().test)
        .collect()
}

#[cfg(test)]
fn run(scope: &Scope) -> Vec<i64> {
    let name = ["orders".to_owned()];
    let columns = ["day", "id", "customer_id", "amount"].map(str::to_owned);
    let relation = Relation {
        name: &name,
        columns: &columns,
    };
    let query = compile(&relation, &tests(), scope).unwrap();
    let mut connection = common::connection(SETUP);
    common::counts(&mut connection, &query, &query.bind(NOV_30, Some(8)))
}

#[cfg(test)]
fn changed(periods: &[(i32, i32)]) -> Scope {
    Scope::Changed {
        column: "day".to_owned(),
        periods: periods
            .iter()
            .map(|(start, end)| (SqlValue::Date(*start), SqlValue::Date(*end)))
            .collect(),
    }
}

#[test]
fn mg_req_0814_incremental_tests_on_changed_periods() {
    // A full refresh evaluates every row.
    assert_eq!(run(&Scope::Full), [2, 4, 3, 2, 0]);
    // The changed period 2026-11-28 alone: the null, the out-of-range amount and the missing
    // customer of 2026-11-27 are not evaluated again. Its `id` 2 duplicates an existing row
    // and counts; the duplicate `id` 1 of 2026-11-27 does not. Its customer 12 is missing
    // from the whole `customers`.
    assert_eq!(run(&changed(&[(NOV_28, NOV_29)])), [1, 1, 1, 1, 0]);
    // Two changed periods.
    assert_eq!(
        run(&changed(&[(NOV_28, NOV_29), (NOV_29, NOV_30)])),
        [1, 1, 2, 1, 0]
    );
    // No changed period: no row-level violation; the row count still covers the table.
    assert_eq!(run(&changed(&[])), [0, 0, 0, 0, 0]);
}
