//! Step 3 of stage 6: Menura's integrity checks run on the versions the manifest pins and pass
//! on zero rows (MG-REQ-0234); a check that errors or runs past its time limit is omitted
//! from `catalog_state` and reported (MG-REQ-0235). Checks of kind `summary` do not run before
//! phase 0.6 (MG-REQ-0237.3).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use arrow::array::Int64Array;
use arrow::record_batch::RecordBatch;
use mergus_adapter::VersionRef;
use mergus_catalog::{CheckState, DocumentId, PinnedTable, add_checks};
use mergus_contracts::generated::mergus_events_v1::MergusEventsSeverity;
use mergus_menura::{Check, IntegrityChecks};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    CancelToken, Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog,
    Environment, Extension, FileSystem, LoadedExtension, MonotonicTime, PortError, SqlValue,
    Timestamp,
};
use mergus_runtime::{
    CHECK_OMITTED, CHECK_TIME_LIMIT, CheckEvent, CheckSession, CheckStatus, Integrity, OmitCause,
    StepFailure, pin_sources, run_checks,
};
use mergus_sim::SimClock;
use serde_json::{Value, json};

use super::fixture::{clock, entry};

fn hash(digit: char) -> String {
    std::iter::repeat_n(digit, 64).collect()
}

/// A check of `kind` on the first of `sources`, whose query is `sql` with `parameters`.
fn check(id: &str, kind: &str, sources: &[&str], sql: &str, parameters: Value) -> Value {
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
fn checks(checks: Vec<Value>) -> Vec<Check> {
    IntegrityChecks {
        model_hash: hash('a'),
        schema_document_id: "schema-1".to_owned(),
        document: json!({
            "contract": "menura.integrity_checks",
            "contract_version": "1.4.0",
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
fn run(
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
    };
    match connection.attach_ducklake(&catalog) {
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
        .query_arrow("SELECT max(snapshot_id) FROM gold.snapshots()", &[])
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
        location: "gold".to_owned(),
        table: table.to_owned(),
        version: VersionRef::new(version),
    }
}

#[test]
fn mg_req_0234_integrity_check_passes_on_zero_rows() {
    let Some(mut connection) = gold() else {
        return;
    };
    for statement in [
        "CREATE TABLE gold.t_customers (id BIGINT)",
        "CREATE TABLE gold.t_orders (id BIGINT, customer_id BIGINT, amount BIGINT)",
        "INSERT INTO gold.t_customers VALUES (1), (2)",
        "INSERT INTO gold.t_orders VALUES (1, 1, 10), (2, 9, 20), (3, 8, 30), (4, 2, 40)",
    ] {
        connection.execute(statement, &[]).unwrap();
    }
    let version = snapshot(connection.as_mut());
    // Committed after the pinned version: the checks do not see it.
    connection
        .execute("INSERT INTO gold.t_orders VALUES (1, 1, 50)", &[])
        .unwrap();
    let tables = [
        pinned("orders", "t_orders", &version),
        pinned("customers", "t_customers", &version),
    ];
    pin_sources(connection.as_mut(), "gold", &tables).unwrap();

    // Parameters listed out of order: each is bound by its `position`, a value unchanged and
    // `time_zone` to `UTC`. The SQL names the logical tables and runs unchanged.
    let checks = checks(vec![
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
    ]);
    let clock = RealClock::new();
    let (integrity, events) = run(connection.as_mut(), &clock, &CancelToken::new(), &checks);
    // The summary check does not run before phase 0.6 (MG-REQ-0237.3).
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

/// A connection that runs a `slow` query until its token is cancelled.
struct Slow {
    inner: Box<dyn DatabaseConnection>,
    token: CancelToken,
    running: Arc<AtomicBool>,
}

impl DatabaseConnection for Slow {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.token = cancel.clone();
    }

    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize, PortError> {
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        if sql.contains("slow") {
            self.running.store(true, Ordering::SeqCst);
            while !self.token.is_cancelled() {
                RealClock::new().sleep(Duration::from_millis(1));
            }
            self.running.store(false, Ordering::SeqCst);
            return Err(PortError::Cancelled);
        }
        self.inner.query_arrow(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}

/// A simulated clock whose time moves only while a `slow` query runs.
struct Gated {
    clock: SimClock,
    running: Arc<AtomicBool>,
}

impl Clock for Gated {
    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    fn monotonic(&self) -> MonotonicTime {
        self.clock.monotonic()
    }

    fn sleep(&self, duration: Duration) {
        if self.running.load(Ordering::SeqCst) {
            self.clock.sleep(duration);
        } else {
            RealClock::new().sleep(Duration::from_millis(1));
        }
    }
}

/// An in-memory DuckDB with an empty `orders`, which times out `slow` queries.
fn slow() -> (Slow, Gated) {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("integrity-cache");
    let mut inner = RealDatabase::new(&cache)
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    inner
        .execute("CREATE TABLE orders (id BIGINT)", &[])
        .unwrap();
    let running = Arc::new(AtomicBool::new(false));
    let connection = Slow {
        inner,
        token: CancelToken::new(),
        running: running.clone(),
    };
    let clock = Gated {
        clock: clock(),
        running,
    };
    (connection, clock)
}

#[test]
fn mg_req_0235_check_error_omitted_and_reported() {
    let (mut connection, clock) = slow();
    let none = json!([]);
    let checks = checks(vec![
        check(
            "broken",
            "population",
            &["orders"],
            "SELECT * FROM missing",
            none.clone(),
        ),
        check(
            "slow",
            "semi_additive",
            &["orders"],
            "SELECT 1 FROM slow",
            none.clone(),
        ),
        check(
            "orders.key",
            "key_uniqueness",
            &["orders"],
            "SELECT id FROM orders",
            none,
        ),
    ]);
    let start = clock.monotonic().elapsed();
    let (integrity, events) = run(&mut connection, &clock, &CancelToken::new(), &checks);
    let integrity = integrity.unwrap();
    assert_eq!(events.len(), 3);
    let broken = format!(
        "diagnostic {CHECK_OMITTED} the integrity check `broken` of `orders` could not run \
         (error): "
    );
    assert!(events[0].starts_with(&broken), "{}", events[0]);
    assert!(events[0].contains("missing"), "{}", events[0]);
    // Cancelled once it ran 10 minutes: timed out.
    let timed_out = format!(
        "diagnostic {CHECK_OMITTED} the integrity check `slow` of `orders` could not run \
         (timeout): "
    );
    assert!(events[1].starts_with(&timed_out), "{}", events[1]);
    assert!(clock.monotonic().elapsed() - start >= CHECK_TIME_LIMIT);
    assert_eq!(CHECK_TIME_LIMIT, Duration::from_secs(600));
    // The rest still runs and passes.
    assert_eq!(events[2], "quality_result orders.key orders passed 0");
    assert_eq!(CHECK_OMITTED, "MG-0210");
    let omitted: Vec<_> = integrity
        .omitted
        .iter()
        .map(|o| (o.check_id.as_str(), matches!(o.cause, OmitCause::Timeout)))
        .collect();
    assert_eq!(omitted, [("broken", false), ("slow", true)]);

    // Omitted, not failed: `catalog_state` lists only the check that ran.
    let mut state = json!({});
    let id = DocumentId {
        origin: "ducklake:prod".to_owned(),
        snapshot: "3".to_owned(),
    };
    let mut orders = entry("orders");
    orders.data_token = Some("2".to_owned());
    let ran: Vec<CheckState<'_>> = integrity
        .results
        .iter()
        .map(|result| CheckState {
            target: &result.target,
            check: result.kind.name(),
            definition_hash: &result.definition_hash,
            passed: result.status == CheckStatus::Passed,
            sources: &result.sources,
        })
        .collect();
    add_checks(&mut state, &id, &[orders], &ran).unwrap();
    let version = json!({"origin": "ducklake:prod", "snapshot": "2"});
    assert_eq!(
        state["checks"],
        json!([{
            "target": "orders",
            "check": "key_uniqueness",
            "definition_hash": hash('1'),
            "status": "passed",
            "verified": [{"source": "orders", "version": version}],
        }])
    );

    // A cancelled run fails the step instead of omitting the check.
    let (mut connection, clock) = slow();
    let cancel = CancelToken::new();
    cancel.cancel();
    let (integrity, events) = run(&mut connection, &clock, &cancel, &checks[1..2]);
    assert_eq!(integrity.unwrap_err().name, "slow");
    assert!(events.is_empty());
}
