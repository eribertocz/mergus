//! MG-REQ-0235: an integrity check that errors or runs past its time limit is omitted from
//! `catalog_state`, reported as a warning, and the rest still run.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use arrow::record_batch::RecordBatch;
use mergus_catalog::{CheckState, DocumentId, add_checks};
use mergus_menura::Check;
use mergus_ports::real::{RealClock, RealDatabase};
use mergus_ports::{
    CancelToken, Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension,
    LoadedExtension, MonotonicTime, PortError, SqlText, SqlValue, Timestamp, sql,
};
use mergus_publish::{CHECK_OMITTED, CHECK_TIME_LIMIT, CheckStatus, Integrity, OmitCause};
use mergus_sim::SimClock;
use serde_json::{Value, json};

use super::fixture::{clock, entry};
use super::integrity::{check, checks, hash, run};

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

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        if sql.as_str().contains("slow") {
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

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog, access)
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
        .execute(&sql!("CREATE TABLE orders (id BIGINT)"), &[])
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

/// A check that errors, one that runs until it times out, and one that passes.
fn three_checks() -> Vec<Check> {
    let none = json!([]);
    checks(vec![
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
    ])
}

/// The `checks` of a `catalog_state` built from what `integrity` ran, whose source `orders`
/// is published at data token `2`.
fn state_checks(integrity: &Integrity) -> Value {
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
    state["checks"].clone()
}

/// Asserts the warning of `check` with `cause`, as `run` reports it.
fn assert_omitted(event: &str, check: &str, cause: &str) {
    let expected = format!(
        "diagnostic {CHECK_OMITTED} the integrity check `{check}` of `orders` could not run \
         ({cause}): "
    );
    assert!(event.starts_with(&expected), "{event}");
}

#[test]
fn mg_req_0235_check_error_omitted_and_reported() {
    let (mut connection, clock) = slow();
    let checks = three_checks();
    let start = clock.monotonic().elapsed();
    let (integrity, events) = run(&mut connection, &clock, &CancelToken::new(), &checks);
    let integrity = integrity.unwrap();
    assert_eq!(events.len(), 3);
    assert_omitted(&events[0], "broken", "error");
    assert!(events[0].contains("missing"), "{}", events[0]);
    // Cancelled once it ran 10 minutes: timed out.
    assert_omitted(&events[1], "slow", "timeout");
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
    let version = json!({"origin": "ducklake:prod", "snapshot": "2"});
    assert_eq!(
        state_checks(&integrity),
        json!([{
            "target": "orders",
            "check": "key_uniqueness",
            "definition_hash": hash('1'),
            "status": "passed",
            "verified": [{"source": "orders", "version": version}],
        }])
    );
}

/// A cancelled run fails the step instead of omitting the check.
#[test]
fn mg_req_0235_cancelled_run_is_not_omitted() {
    let (mut connection, clock) = slow();
    let cancel = CancelToken::new();
    cancel.cancel();
    let (integrity, events) = run(&mut connection, &clock, &cancel, &three_checks()[1..2]);
    assert_eq!(integrity.unwrap_err().name, "slow");
    assert!(events.is_empty());
}
