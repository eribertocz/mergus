//! MG-REQ-0426, MG-REQ-0427 and MG-REQ-0430: the replica, the load budget and the time
//! window, checked on the statements sent to a scripted `Database` port and on a simulated
//! clock.

use crate::scripted;

use std::collections::BTreeMap;
use std::error::Error;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use arrow::array::{ArrayRef, StringArray};
use arrow::record_batch::RecordBatch;
use mergus_ports::{Clock, Message, PortError, SqlValue, Timestamp};
use mergus_project::{ConfigFile, Source};
use mergus_source::{
    Brake, Budget, Load, LoadKind, SourceCare, Window, attach_postgres, read_with_brake,
    wait_for_window,
};
use scripted::{Recorded, START, Scripted, WHOLE, clock_at, ids, orders};
use serde_json::{Value, json};

/// The parameters of every statement of `database` whose text starts with `prefix`.
fn params_of(database: &Scripted, prefix: &str) -> Vec<Vec<SqlValue>> {
    database
        .statements()
        .into_iter()
        .filter(|(sql, _)| sql.starts_with(prefix))
        .map(|(_, params)| params)
        .collect()
}

fn source(options: &Value) -> Source {
    let mut value = json!({
        "kind": "database",
        "engine": "postgresql",
        "connection": "{ secret = \"erp\" }",
        "tables": { "orders": { "key": "id" } }
    });
    for (key, option) in options.as_object().into_iter().flatten() {
        value[key] = option.clone();
    }
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "code/sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

/// A PostgreSQL server that answers `version()` and serves `orders` in chunks.
fn server(total: i64) -> Scripted {
    Scripted::new(move |sql, params| {
        if sql.starts_with("SELECT * FROM postgres_query") {
            let column: ArrayRef = Arc::new(StringArray::from(vec!["PostgreSQL 17.2"]));
            return Ok(RecordBatch::try_from_iter([("version", column)])
                .into_iter()
                .collect());
        }
        // Rows for a read with no limit would never end the read.
        let Some(SqlValue::Integer(limit)) = params.last() else {
            return Err(PortError::Failed(Message::said(format!(
                "no chunk is asked for: {sql}"
            ))));
        };
        let after = match params.first() {
            Some(SqlValue::Integer(after)) if params.len() == 2 => *after,
            _ => 0,
        };
        Ok(ids(after + 1, (*limit).min(total - after).max(0)))
    })
}

#[test]
fn mg_req_0426_queries_go_to_replica() {
    let secrets = BTreeMap::from([
        ("{ secret = \"erp\" }", "postgresql://primary/erp"),
        ("{ secret = \"erp_replica\" }", "postgresql://replica/erp"),
    ]);
    for (options, expected) in [
        (
            json!({ "replica": "{ secret = \"erp_replica\" }" }),
            "postgresql://replica/erp",
        ),
        (json!({}), "postgresql://primary/erp"),
    ] {
        let care = SourceCare::of(&source(&options), "prod");
        let reference = care.extraction_reference().unwrap();
        let value = secrets[reference].to_owned();
        let database = server(3);
        let mut attached =
            attach_postgres(&database, "erp", &care.postgres_source("erp", value)).unwrap();
        let clock = Recorded::new(clock_at(START));
        let mut brake = Brake::new(&care.budget());
        read_with_brake(&mut attached, "erp", &orders(), WHOLE, &mut brake, &clock).unwrap();
        let secrets_created = params_of(&database, "CREATE TEMPORARY SECRET");
        assert_eq!(
            secrets_created,
            // The secret holds the value with the session parameters of MG-REQ-0429.2.
            vec![vec![SqlValue::Text(format!(
                "{expected}?application_name=mergus&options=-c%20lock_timeout%3D5000&sslmode=verify-full"
            ))]]
        );
        let reads = params_of(&database, "SELECT * FROM \"erp\".\"orders\"");
        // Three rows fit one chunk of the `prod` default budget, 10 000 rows.
        assert_eq!(reads.len(), 1, "{:?}", database.statements());
    }
}

#[test]
fn mg_req_0427_connections_never_exceed_budget() {
    let table = [
        (Load::Low, 1, 10_000, Duration::from_secs(1)),
        (Load::Normal, 2, 50_000, Duration::from_millis(200)),
        (Load::High, 4, 100_000, Duration::ZERO),
    ];
    for (load, connections, chunk_rows, pause) in table {
        for max_connections in 1..=5_u32 {
            let expected = Budget {
                connections: connections.min(max_connections),
                chunk_rows: NonZeroU32::new(chunk_rows).unwrap(),
                pause,
            };
            budget_is_kept(load, max_connections, expected).unwrap();
        }
    }
    let defaults = SourceCare::of(&source(&json!({})), "prod");
    assert_eq!((defaults.load, defaults.max_connections), (Load::Low, 2));
    let elsewhere = SourceCare::of(&source(&json!({})), "dev");
    assert_eq!(elsewhere.load, Load::Normal);
    assert_eq!(defaults.query_timeout, Duration::from_secs(600));
}

/// Checks that a source of `load` and `max_connections` gets the budget `expected`, that
/// its pool is no larger, and that its chunks and pauses follow it.
fn budget_is_kept(
    load: Load,
    max_connections: u32,
    expected: Budget,
) -> Result<(), Box<dyn Error>> {
    let options = json!({ "load": load.to_string(), "max_connections": max_connections });
    let care = SourceCare::of(&source(&options), "dev");
    let budget = care.budget();
    assert_eq!(budget, expected, "{load} {max_connections}");
    assert!(budget.connections <= max_connections);
    // The chunk size is the table's, never one the caller gives (MG-REQ-0427).
    let rows = i64::from(expected.chunk_rows.get());
    let database = server(rows * 2 + 1);
    let pg = care.postgres_source("erp", "postgresql://primary/erp".to_owned());
    let mut attached = attach_postgres(&database, "erp", &pg)?;
    let pool = params_of(&database, "SET pg_pool_max_connections");
    let connections = SqlValue::Integer(i64::from(budget.connections));
    assert_eq!(pool, vec![vec![connections]]);
    let clock = Recorded::new(clock_at(START));
    let mut brake = Brake::new(&budget);
    let read = read_with_brake(&mut attached, "erp", &orders(), WHOLE, &mut brake, &clock);
    assert!(read.is_ok());
    let limits: Vec<_> = params_of(&database, "SELECT * FROM \"erp\".\"orders\"")
        .into_iter()
        .map(|params| params.last().cloned())
        .collect();
    let limit = Some(SqlValue::Integer(rows));
    assert_eq!(limits, vec![limit.clone(), limit.clone(), limit]);
    let pauses = if budget.pause.is_zero() {
        Vec::new()
    } else {
        vec![budget.pause; 2]
    };
    assert_eq!(clock.sleeps(), pauses);
    Ok(())
}

/// The window from `start` to `end`.
#[cfg(test)]
fn window(start: &str, end: &str) -> Window {
    Window::parse(&json!({ "start": start, "end": end })).unwrap()
}

#[test]
fn mg_req_0430_full_loads_wait_for_window() {
    let night = window("01:00:00", "03:00:00");
    for (kind, waits) in [
        (LoadKind::Full, true),
        (LoadKind::Backfill, true),
        (LoadKind::Incremental, false),
    ] {
        let clock = clock_at(START);
        let waited = wait_for_window(&*clock, Some(&night), kind);
        let expected = if waits {
            // From 23:15:14 to 01:00:00.
            Duration::from_secs(3_600 + 44 * 60 + 46)
        } else {
            Duration::ZERO
        };
        assert_eq!(waited, expected, "{kind:?}");
        assert_eq!(night.contains(clock.now()), waits, "{kind:?}");
    }
    let clock = clock_at(START);
    assert_eq!(
        wait_for_window(&*clock, None, LoadKind::Full),
        Duration::ZERO
    );
    let across_midnight = window("22:00:00", "02:00:00");
    assert_eq!(
        wait_for_window(&*clock, Some(&across_midnight), LoadKind::Full),
        Duration::ZERO
    );
    let morning = window("23:16:00", "23:20:00");
    assert_eq!(
        wait_for_window(&*clock, Some(&morning), LoadKind::Full),
        Duration::from_secs(46)
    );
    assert_eq!(night.to_string(), "01:00-03:00");
    let care = SourceCare::of(
        &source(&json!({ "window": { "start": "01:00:00", "end": "03:00:00" } })),
        "prod",
    );
    assert_eq!(care.window, Some(night));
    for other in [
        json!("01:00-03:00"),
        json!({ "start": "01:00", "end": "03:00" }),
        json!({ "start": "01:00:00" }),
    ] {
        assert_eq!(Window::parse(&other), None, "{other}");
    }
}

#[test]
fn mg_req_0430_window_is_open_from_its_start_to_its_end() {
    const HOUR: i64 = 3_600;
    for (start, end, second, open) in [
        ("22:00:00", "02:00:00", 22 * HOUR - 1, false),
        ("22:00:00", "02:00:00", 22 * HOUR, true),
        ("22:00:00", "02:00:00", 2 * HOUR - 1, true),
        ("22:00:00", "02:00:00", 2 * HOUR, false),
        ("01:00:30", "03:00:00", HOUR + 29, false),
        ("01:00:30", "03:00:00", HOUR + 30, true),
        ("01:00:30", "03:00:00", 3 * HOUR, false),
        ("05:00:00", "05:00:00", 12 * HOUR, true),
    ] {
        let read = window(start, end);
        let now = Timestamp::from_unix_nanos(i128::from(second) * 1_000_000_000);
        assert_eq!(
            read.contains(now),
            open,
            "{start} to {end} at second {second}"
        );
    }
}
