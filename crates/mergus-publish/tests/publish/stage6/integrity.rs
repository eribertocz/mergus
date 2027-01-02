//! Step 3 of stage 6: Menura's integrity checks run on the versions the manifest pins and pass
//! on zero rows (MG-REQ-0234). Checks of kind `summary` run in step 4, after their
//! summary is built (MG-REQ-0237.6). The helpers here also serve the omitted checks of MG-REQ-0235.

use std::path::PathBuf;

use arrow::array::Int64Array;
use mergus_adapter::VersionRef;
use mergus_contracts::generated::mergus_events_v1::MergusEventsSeverity;
use mergus_menura::{Check, IntegrityChecks};
use mergus_plan::StepFailure;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    CancelToken, Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog,
    Environment, FileSystem, PortError, SqlText, sql,
};
use mergus_publish::{
    CheckEvent, CheckSession, CheckStatus, Integrity, PinnedTable, pin_sources, run_checks,
};
use serde_json::{Value, json};

pub(super) fn hash(digit: char) -> String {
    std::iter::repeat_n(digit, 64).collect()
}

/// A check of `kind` on the first of `sources`, whose query is `sql` with `parameters`.
pub(super) fn check(id: &str, kind: &str, sources: &[&str], sql: &str, parameters: Value) -> Value {
    json!({
        "check_id": id,
        "kind": kind,
        "target": sources[0],
        "definition_hash": hash('1'),
        "sql": sql,
        "parameters": parameters,
        "sources": sources,
    })
}

fn time_zone(position: u32) -> Value {
    json!({"position": position, "logical_type": {"kind": "text"}, "binding": "time_zone"})
}

fn one(position: u32) -> Value {
    let bigint = json!({"kind": "integer", "bits": 64, "signed": true});
    json!({"position": position, "logical_type": bigint, "value": 1})
}

/// The checks of an `integrity_checks` document of `checks`.
pub(super) fn checks(checks: Vec<Value>) -> Vec<Check> {
    IntegrityChecks {
        model_hash: hash('a'),
        schema_document_id: "schema-1".to_owned(),
        document: json!({
            "contract": "menura.integrity_checks",
            "contract_version": "1.5.0",
            "model_hash": hash('a'),
            "dialect": "duckdb",
            "checks": checks,
        }),
    }
    .checks()
    .unwrap()
}

/// Runs `checks` and gives what was reported, as `quality_result <test> <model> <status>
/// <failing_rows>` or `diagnostic <code> <message>`.
pub(super) fn run(
    connection: &mut dyn DatabaseConnection,
    clock: &dyn Clock,
    cancel: &CancelToken,
    checks: &[Check],
) -> (Result<Integrity, StepFailure>, Vec<String>) {
    let mut events = Vec::new();
    let mut session = CheckSession {
        connection,
        clock,
        cancel,
    };
    let integrity = run_checks(&mut session, checks, &mut |event| {
        events.push(match event {
            CheckEvent::Result(result) => format!(
                "quality_result {} {} {} {}",
                result.check_id,
                result.target,
                result.status.name(),
                result.failing_rows
            ),
            CheckEvent::Omitted(omitted) => {
                assert_eq!(omitted.severity(), MergusEventsSeverity::Warning);
                format!("diagnostic {} {}", omitted.code(), omitted.message())
            }
        });
    });
    (integrity, events)
}

/// A connection with a DuckLake catalog attached as `gold`, or `None` when the `ducklake`
/// extension is not cached and cannot be downloaded, except in CI, where that fails.
fn gold() -> Option<Box<dyn DatabaseConnection>> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let cache = RealEnvironment.cache_dir()?;
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("integrity-gold");
    let _ = RealFileSystem.remove_dir_all(&dir);
    RealFileSystem.create_dir_all(&dir.join("data")).unwrap();
    let mut connection = RealDatabase::new(&cache)
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    let catalog = DuckLakeCatalog {
        alias: "gold".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    match connection.attach_ducklake(&catalog, &mergus_ports::DuckLakeAccess::default()) {
        Ok(()) => Some(connection),
        Err(error @ PortError::ExtensionUnavailable { .. }) => {
            assert!(
                !in_ci,
                "the `ducklake` extension is unavailable in CI: {error}"
            );
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// The latest snapshot of `gold`.
fn snapshot(connection: &mut dyn DatabaseConnection) -> String {
    let batches = connection
        .query_arrow(&sql!("SELECT max(snapshot_id) FROM gold.snapshots()"), &[])
        .unwrap();
    let column = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    column.value(0).to_string()
}

fn pinned(name: &str, table: &str, version: &str) -> PinnedTable {
    PinnedTable {
        name: name.to_owned(),
        table: table.to_owned(),
        version: VersionRef::new(version),
        staged: None,
    }
}

/// A gold connection where `orders` and `customers` read their version pinned before a later
/// commit adds a duplicate order; `None` without the `ducklake` extension.
fn pinned_gold() -> Option<Box<dyn DatabaseConnection>> {
    let mut connection = gold()?;
    for statement in [
        "CREATE TABLE gold.t_customers (id BIGINT)",
        "CREATE TABLE gold.t_orders (id BIGINT, customer_id BIGINT, amount BIGINT)",
        "INSERT INTO gold.t_customers VALUES (1), (2)",
        "INSERT INTO gold.t_orders VALUES (1, 1, 10), (2, 9, 20), (3, 8, 30), (4, 2, 40)",
    ] {
        connection
            .execute(&SqlText::external(statement), &[])
            .unwrap();
    }
    let version = snapshot(connection.as_mut());
    // Committed after the pinned version: the checks do not see it.
    connection
        .execute(&sql!("INSERT INTO gold.t_orders VALUES (1, 1, 50)"), &[])
        .unwrap();
    let tables = [
        pinned("orders", "t_orders", &version),
        pinned("customers", "t_customers", &version),
    ];
    pin_sources(connection.as_mut(), "gold", &tables).unwrap();
    Some(connection)
}

/// A uniqueness check that passes, an orphan check that fails, and a summary check.
/// Parameters are listed out of order: each is bound by its `position`, a value unchanged and
/// `time_zone` to `UTC`. The SQL names the logical tables and runs unchanged.
fn zero_row_checks() -> Vec<Check> {
    checks(vec![
        check(
            "orders.key",
            "key_uniqueness",
            &["orders"],
            "SELECT id FROM orders GROUP BY id HAVING count(*) > $1 AND $2 = 'UTC'",
            json!([time_zone(2), one(1)]),
        ),
        check(
            "orders.customer",
            "orphan_keys",
            &["orders", "customers"],
            "SELECT o.id, o.amount FROM orders o LEFT JOIN customers c ON o.customer_id = c.id \
             WHERE c.id IS NULL AND $1 = 'UTC'",
            json!([time_zone(1)]),
        ),
        check("by_month", "summary", &["orders"], "SELECT 1", json!([])),
    ])
}

#[test]
fn mg_req_0234_integrity_check_passes_on_zero_rows() {
    let Some(mut connection) = pinned_gold() else {
        return;
    };
    let clock = RealClock::new();
    let checks = zero_row_checks();
    let (integrity, events) = run(connection.as_mut(), &clock, &CancelToken::new(), &checks);
    // The summary check runs in step 4, not here (MG-REQ-0237.6).
    assert_eq!(
        events,
        [
            "quality_result orders.key orders passed 0",
            "quality_result orders.customer orders failed 2",
        ]
    );
    let integrity = integrity.unwrap();
    let statuses: Vec<_> = integrity
        .results
        .iter()
        .map(|result| (result.check_id.as_str(), result.status))
        .collect();
    assert_eq!(
        statuses,
        [
            ("orders.key", CheckStatus::Passed),
            ("orders.customer", CheckStatus::Failed)
        ]
    );
    assert!(integrity.omitted.is_empty());
    // No returned row is kept or reported: only the count (MG-REQ-0234.2).
    assert!(!events.iter().any(|event| event.contains(" 20")));
}
