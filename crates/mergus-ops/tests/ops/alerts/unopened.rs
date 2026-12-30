//! Operations that a check cannot open: what a wait can change, and what it cannot
//! (MG-REQ-1124.6).

use std::path::PathBuf;
use std::time::Duration;

use mergus_ops::OpsError;
use mergus_ops::alerts::{AlertPorts, Check, check};
use mergus_ports::{Clock, Database, DatabaseConnection, DatabaseLocation, Message, PortError};

use crate::alerts::common::alerts::{Bench, failed_run, findings};
use crate::alerts::common::{FILES, RUN, settings};

/// Operations that fail to open, always with the same error.
struct Failing(PortError);

impl Database for Failing {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(self.0.clone())
    }
}

/// The error of a check whose operations fail with `error`, and how long it waited.
fn waited(name: &str, error: PortError) -> (OpsError, Duration) {
    let bench = Bench::new(name, 3);
    let ports = AlertPorts {
        database: &Failing(error),
        files: &FILES,
        network: &bench.receiver,
        clock: &*bench.clock,
        random: &bench.random,
    };
    let checked = Check {
        project: "shop",
        environment: "prod",
        run_id: RUN,
        findings: findings(&failed_run(), 1, 10),
        webhook: None,
    };
    let before = bench.clock.monotonic().elapsed();
    let error = check(ports, &settings(&bench.root), &checked).unwrap_err();
    (error, bench.clock.monotonic().elapsed() - before)
}

#[test]
fn mg_req_1124_6_only_busy_operations_are_tried_again() {
    let detail = "database is locked".to_owned();
    let (error, time) = waited("alerts-busy", PortError::Contended { detail });
    assert!(error.to_string().contains("database is locked"), "{error}");
    assert_eq!(time, Duration::from_secs(10));
    let missing = PortError::ExtensionUnavailable {
        extension: "sqlite".to_owned(),
        host: "extensions.duckdb.org".to_owned(),
        cache_dir: PathBuf::from("/cache"),
    };
    let broken = PortError::Failed(Message::said("file is not a database"));
    for (error, words) in [
        (missing, "extensions.duckdb.org"),
        (broken, "not a database"),
    ] {
        let (error, time) = waited("alerts-unopened", error);
        assert!(error.to_string().contains(words), "{error}");
        assert_eq!(time, Duration::ZERO, "{words}");
    }
}
