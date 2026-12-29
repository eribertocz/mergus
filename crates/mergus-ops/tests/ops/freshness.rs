//! MG-REQ-0731.1 and MG-REQ-0731.2: when each raw table was last checked by a run of an
//! environment, and the expected duration of a run.

#[cfg(test)]
use crate::common;

use std::time::Duration;

use common::{FILES, database, reopen, settings, temp_root};
use mergus_ops::{OpsStore, freshness_facts, rfc3339};
use mergus_ports::{SqlValue, sql};

#[cfg(test)]
fn text(value: &str) -> SqlValue {
    SqlValue::Text(value.to_owned())
}

#[cfg(test)]
/// Inserts the `runs` row of `run`, of command `run` and `duration_ms`.
fn run(
    store: &mut OpsStore,
    (run, environment, started_at, status, duration): (&str, &str, &str, &str, i64),
) {
    store
        .execute(
            &sql!(
                "INSERT INTO {into} (run_id, command, environment, started_at, status, duration_ms) \
             VALUES (?, 'run', ?, CAST(? AS TIMESTAMP), ?, ?)", into = common::table("runs")),
            &[
                text(run),
                text(environment),
                text(started_at),
                text(status),
                SqlValue::Integer(duration),
            ],
        )
        .map(drop)
        .unwrap_or_else(|error| panic!("{error}"));
}

#[cfg(test)]
/// Inserts the `loads` row of a load of `run`.
fn load(
    store: &mut OpsStore,
    (run, source, table, started_at, status): (&str, &str, &str, &str, &str),
) {
    store
        .execute(
            &sql!(
                "INSERT INTO {into} (run_id, source, table_name, mode, rows, status, started_at) \
             VALUES (?, ?, ?, 'incremental', 0, ?, CAST(? AS TIMESTAMP))",
                into = common::table("loads")
            ),
            &[
                text(run),
                text(source),
                text(table),
                text(status),
                text(started_at),
            ],
        )
        .map(drop)
        .unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn mg_req_0731_raw_tables_last_checked_by_the_environment() {
    let root = temp_root("freshness");
    let empty = freshness_facts(&database(&root), &FILES, &settings(&root), "prod").unwrap();
    assert!(empty.last_checked.is_empty() && empty.expected.is_none());
    let mut store = reopen(&root);
    for row in [
        ("a1", "prod", "2026-11-22T08:00:00Z", "succeeded", 1_000),
        ("a2", "prod", "2026-11-22T09:00:00Z", "succeeded", 3_000),
        ("a3", "prod", "2026-11-22T10:00:00Z", "failed", 9_000),
        ("s1", "staging", "2026-11-22T11:00:00Z", "succeeded", 5_000),
    ] {
        run(&mut store, row);
    }
    for row in [
        ("a1", "erp", "orders", "2026-11-22T08:00:01Z", "succeeded"),
        ("a2", "erp", "orders", "2026-11-22T09:00:01Z", "succeeded"),
        ("a3", "erp", "orders", "2026-11-22T10:00:01Z", "failed"),
        ("a2", "erp", "items", "2026-11-22T09:00:02Z", "succeeded"),
        ("s1", "erp", "items", "2026-11-22T11:00:01Z", "succeeded"),
    ] {
        load(&mut store, row);
    }
    drop(store);
    let facts = freshness_facts(&database(&root), &FILES, &settings(&root), "prod").unwrap();
    // The newest succeeded load of a run of `prod`; a failed one and another environment's
    // do not count.
    let key = |table: &str| ("erp".to_owned(), table.to_owned());
    assert_eq!(
        rfc3339(facts.last_checked[&key("orders")]),
        "2026-11-22T09:00:01.000Z"
    );
    assert_eq!(
        rfc3339(facts.last_checked[&key("items")]),
        "2026-11-22T09:00:02.000Z"
    );
    // Two succeeded runs are fewer than 3: no expected duration.
    assert_eq!(facts.expected, None);
    let mut store = reopen(&root);
    run(
        &mut store,
        ("a4", "prod", "2026-11-22T12:00:00Z", "succeeded", 2_000),
    );
    drop(store);
    let facts = freshness_facts(&database(&root), &FILES, &settings(&root), "prod").unwrap();
    assert_eq!(facts.expected, Some(Duration::from_millis(2_000)));
}
