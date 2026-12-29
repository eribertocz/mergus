//! MG-REQ-0740.1: what `why` reads of the ops tables to tell the changed inputs of a run: the
//! newest earlier run that computed the model, and the raw loads with rows since it.

#[cfg(test)]
use crate::common;

use std::collections::BTreeSet;

use common::{FILES, database, reopen, settings, temp_root};
use mergus_ops::{OpsStore, newest_run};
use mergus_ports::{SqlText, SqlValue, sql};

#[cfg(test)]
fn text(value: &str) -> SqlValue {
    SqlValue::Text(value.to_owned())
}

#[cfg(test)]
/// Runs `sql` with `params` on `store`.
fn insert(store: &mut OpsStore, sql: &SqlText, params: &[SqlValue]) {
    store
        .execute(sql, params)
        .map(drop)
        .unwrap_or_else(|error| panic!("{error}"));
}

#[cfg(test)]
/// The `runs` row of the run `run` of `prod`, started at `at`, and its succeeded step of
/// `model` with `step_id`.
fn run_with_step(store: &mut OpsStore, (run, at): (&str, &str), (model, step_id): (&str, &str)) {
    insert(
        store,
        &sql!(
            "INSERT INTO {into} (run_id, command, environment, started_at, status) \
         VALUES (?, 'run', 'prod', CAST(? AS TIMESTAMP), 'succeeded')",
            into = common::table("runs")
        ),
        &[text(run), text(at)],
    );
    insert(
        store,
        &sql!(
            "INSERT INTO {into} (run_id, step_id, model, engine, status, started_at) \
         VALUES (?, ?, ?, 'duckdb', 'succeeded', CAST(? AS TIMESTAMP))",
            into = common::table("steps")
        ),
        &[text(run), text(step_id), text(model), text(at)],
    );
}

#[cfg(test)]
/// A succeeded load of `erp.<table>` of `rows` rows that finished at `at`, by the run
/// `run` of `environment`.
fn load(
    store: &mut OpsStore,
    (run, environment): (&str, &str),
    (table, rows, at): (&str, i64, &str),
) {
    insert(
        store,
        &sql!(
            "INSERT INTO {into} (run_id, command, environment, started_at, status) \
         VALUES (?, 'load', ?, CAST(? AS TIMESTAMP), 'succeeded')",
            into = common::table("runs")
        ),
        &[text(run), text(environment), text(at)],
    );
    insert(
        store,
        &sql!(
            "INSERT INTO {into} (run_id, source, table_name, mode, rows, status, started_at, \
         finished_at) VALUES (?, 'erp', ?, 'incremental', ?, 'succeeded', \
         CAST(? AS TIMESTAMP), CAST(? AS TIMESTAMP))",
            into = common::table("loads")
        ),
        &[
            text(run),
            text(table),
            SqlValue::Integer(rows),
            text(at),
            text(at),
        ],
    );
}

#[test]
fn mg_req_0740_changed_inputs_since_the_earlier_run() {
    let root = temp_root("why");
    let mut store = reopen(&root);
    run_with_step(&mut store, ("r1", "2026-11-22T08:00:00Z"), ("kpi", "f1"));
    drop(store);
    // No earlier run computed `kpi`: the caller lists every input.
    let first = newest_run(&database(&root), &FILES, &settings(&root), "prod", "kpi")
        .unwrap()
        .unwrap();
    assert_eq!(first.run_id, "r1");
    assert_eq!(first.earlier, None);
    assert!(first.loaded.is_empty());
    let mut store = reopen(&root);
    // Between r1 and r2: a load of `orders` with rows, a load of `items` with none, a load
    // of `customers` with rows by a run of `staging`, and a load of `refunds` with rows that
    // finished after r2 started.
    load(
        &mut store,
        ("l1", "prod"),
        ("orders", 4, "2026-11-22T08:30:00Z"),
    );
    load(
        &mut store,
        ("l2", "prod"),
        ("items", 0, "2026-11-22T08:40:00Z"),
    );
    load(
        &mut store,
        ("l3", "staging"),
        ("customers", 3, "2026-11-22T08:45:00Z"),
    );
    load(
        &mut store,
        ("l4", "prod"),
        ("refunds", 2, "2026-11-22T09:30:00Z"),
    );
    run_with_step(&mut store, ("r2", "2026-11-22T09:00:00Z"), ("kpi", "f2"));
    drop(store);
    let second = newest_run(&database(&root), &FILES, &settings(&root), "prod", "kpi")
        .unwrap()
        .unwrap();
    assert_eq!(second.run_id, "r2");
    let earlier = second.earlier.unwrap();
    assert_eq!(earlier.run_id, "r1");
    assert_eq!(earlier.steps.get("kpi").map(String::as_str), Some("f1"));
    assert_eq!(
        second.loaded,
        BTreeSet::from([("erp".to_owned(), "orders".to_owned())])
    );
}
