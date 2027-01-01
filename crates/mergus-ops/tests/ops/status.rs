//! The health of every table of a manifest (MG-REQ-1121).

#[cfg(test)]
use crate::common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{FILES, NOW, database, reopen, settings, temp_root};
use mergus_contracts::generated::mergus_manifest_v1::{
    HealthStatus, MergusManifest, QualityStatus, Table,
};
use mergus_ops::{Checked, MissingTable, OpsStore, breach_reason, publication_health, status};
use mergus_ports::{FileSystem, SqlValue, Timestamp, sql};
use serde_json::{Value, json};

/// The run that published the manifest.
const PUBLISHER: &str = "0af7651916cd43dd8448eb211c80319c";

/// A run after the publication that failed on `orders` and on `revenue`.
const FAILED: &str = "1bf92f3577b34da6a3ce929d0e0e4736";

/// A later run whose `revenue` step succeeded.
const LATER: &str = "2bf92f3577b34da6a3ce929d0e0e4736";

/// A run before the publication that failed on `shops`.
const BEFORE: &str = "3bf92f3577b34da6a3ce929d0e0e4736";

/// A run of another environment that failed on `shops`.
const ELSEWHERE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

#[cfg(test)]
/// The entry of the table `name`: data as of `data_as_of` with the target `fresh`, and
/// `warned` tests warned.
fn table(name: &str, data_as_of: Option<&str>, fresh: Option<&str>, warned: i64) -> Value {
    let mut freshness = serde_json::Map::new();
    if let Some(data_as_of) = data_as_of {
        freshness.insert("data_as_of".to_owned(), json!(data_as_of));
    }
    if let Some(fresh) = fresh {
        freshness.insert("fresh".to_owned(), json!(fresh));
    }
    let quality = if warned > 0 { "warned" } else { "passed" };
    json!({
        "name": name, "physical": format!("{name}__1"), "level": "A", "engine": "ducklake",
        "location": "gold", "encrypted": false, "live": false, "freshness": freshness,
        "pin": {"kind": "live"},
        "quality": {"status": quality, "passed": 1, "warned": warned, "failed": 0},
        "health": {"status": "healthy"},
    })
}

#[cfg(test)]
/// The manifest of `PUBLISHER` in `prod` with `tables`.
fn manifest(tables: Vec<Value>) -> MergusManifest {
    serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "prod",
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "42"},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": "42"},
        "published_at": "2026-11-22T10:00:05.000Z", "readable_until": "2026-11-29T10:00:05.000Z",
        "catalogs": [], "tables": tables,
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": PUBLISHER, "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap()
}

#[cfg(test)]
/// Inserts the `runs` row of `run` in `environment`, started at `started_at`.
fn run(store: &mut OpsStore, run: &str, environment: &str, started_at: &str, status: &str) {
    let params = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(environment.to_owned()),
        SqlValue::Text(started_at.to_owned()),
        SqlValue::Text(status.to_owned()),
    ];
    store
        .execute(
            &sql!(
                "INSERT INTO {into} (run_id, command, environment, started_at, status) \
             VALUES (?, 'run', ?, CAST(? AS TIMESTAMP), ?)",
                into = common::table("runs")
            ),
            &params,
        )
        .unwrap();
}

#[cfg(test)]
/// Inserts the `steps` row of `run` for `model`, started at `started_at`.
fn step(store: &mut OpsStore, run: &str, model: &str, started_at: &str, status: &str) {
    let params = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(format!("s_{model}")),
        SqlValue::Text(model.to_owned()),
        SqlValue::Text(status.to_owned()),
        SqlValue::Text(started_at.to_owned()),
    ];
    store
        .execute(
            &sql!(
                "INSERT INTO {into} (run_id, step_id, model, engine, status, started_at) \
             VALUES (?, ?, ?, 'duckdb', ?, CAST(? AS TIMESTAMP))",
                into = common::table("steps")
            ),
            &params,
        )
        .unwrap();
}

/// The model, time of day and status of one step.
type Step = (&'static str, &'static str, &'static str);

/// A run, its environment, start and status, and its steps.
type Run = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [Step],
);

/// The runs around the publication.
const RUNS: [Run; 5] = [
    (
        BEFORE,
        "prod",
        "2026-11-22T09:00:00Z",
        "failed",
        &[("gold.sales.shops", "09:00:01", "failed")],
    ),
    (
        PUBLISHER,
        "prod",
        "2026-11-22T10:00:00Z",
        "succeeded",
        &[("gold.sales.shops", "10:00:01", "succeeded")],
    ),
    (
        FAILED,
        "prod",
        "2026-11-22T11:00:00Z",
        "failed",
        &[
            ("gold.sales.orders", "11:00:01", "failed"),
            ("gold.sales.revenue", "11:00:02", "failed"),
        ],
    ),
    (
        LATER,
        "prod",
        "2026-11-22T12:00:00Z",
        "succeeded",
        &[("gold.sales.revenue", "12:00:01", "succeeded")],
    ),
    (
        ELSEWHERE,
        "staging",
        "2026-11-22T13:00:00Z",
        "failed",
        &[("gold.sales.shops", "13:00:01", "failed")],
    ),
];

#[cfg(test)]
/// The ops tables of [`RUNS`], and the report of `FAILED`.
fn history(root: &Path) {
    let mut store = reopen(root);
    for (id, environment, started_at, status, steps) in RUNS {
        run(&mut store, id, environment, started_at, status);
        for (model, time, outcome) in steps {
            step(
                &mut store,
                id,
                model,
                &format!("2026-11-22T{time}Z"),
                outcome,
            );
        }
    }
    drop(store);
    let report = json!({"run_id": FAILED, "error_code": "MG-0701"});
    common::keep_report(root, FAILED, &report);
}

#[cfg(test)]
/// The document of [`mg_req_1121_status_combines_three_signals`].
fn expected() -> Value {
    json!({
        "contract": "mergus_status",
        "contract_version": 1,
        "environment": "prod",
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736",
        "checked_at": "2026-11-22T23:15:14.000Z",
        "tables": [
            {"name": "gold.sales.orders", "state": "failing", "reasons": [
                format!("last run {FAILED} failed: MG-0701"),
                "inputs last checked 2026-11-21T00:00:00.000Z, older than 6h".to_owned(),
                "1 tests warned".to_owned(),
            ]},
            {"name": "gold.sales.revenue", "state": "warning", "reasons": ["2 tests warned"]},
            {"name": "gold.sales.shops", "state": "healthy", "reasons": []},
            {"name": "gold.sales.stock", "state": "warning", "reasons": [
                "inputs last checked 2026-11-22T20:00:00.000Z, older than 1h"
            ]},
        ],
    })
}

#[test]
fn mg_req_1121_status_combines_three_signals() {
    let root = temp_root("status");
    history(&root);
    // NOW is 2026-11-22T23:15:14Z.
    let manifest = manifest(vec![
        table(
            "gold.sales.stock",
            Some("2026-11-22T20:00:00.000Z"),
            Some("1h"),
            0,
        ),
        table(
            "gold.sales.shops",
            Some("2026-11-22T23:00:00.000Z"),
            Some("1h"),
            0,
        ),
        table("gold.sales.revenue", None, Some("1h"), 2),
        table(
            "gold.sales.orders",
            Some("2026-11-21T00:00:00.000Z"),
            Some("6h"),
            1,
        ),
    ]);
    // The caller judged `stock` and `orders` in breach (MG-REQ-0732.1).
    let breaches: BTreeMap<String, String> = [
        ("gold.sales.orders", "2026-11-21T00:00:00.000Z", "6h"),
        ("gold.sales.stock", "2026-11-22T20:00:00.000Z", "1h"),
    ]
    .into_iter()
    .map(|(name, at, fresh)| (name.to_owned(), breach_reason(at, fresh)))
    .collect();
    let checked = Checked {
        manifest: &manifest,
        breaches: &breaches,
        now: Timestamp::from_unix_nanos(NOW),
        raw_completed_at: None,
        missing: &[],
    };
    let document = status(&database(), &FILES, &settings(&root), &checked).unwrap();
    assert_eq!(document.value(), &expected());
}

#[test]
fn mg_req_1121_status_without_ops_database_changes_nothing() {
    let root = temp_root("status-empty");
    let settings = settings(&root);
    let manifest = manifest(vec![table("gold.sales.shops", None, None, 0)]);
    let checked = Checked {
        manifest: &manifest,
        breaches: &BTreeMap::new(),
        now: Timestamp::from_unix_nanos(NOW),
        raw_completed_at: None,
        missing: &[],
    };
    let document = status(&database(), &FILES, &settings, &checked).unwrap();
    assert_eq!(
        document.value()["tables"],
        json!([{"name": "gold.sales.shops", "state": "healthy", "reasons": []}])
    );
    assert!(!FILES.exists(common::file(&settings)).unwrap());
    assert_eq!(document.value().get("missing_tables"), None);
    assert_eq!(document.value().get("raw_completed_at"), None);
}

/// The tables that raw lacks are told, with the date of the raw that the tables come from.
#[test]
fn mg_req_0754_3_the_status_has_the_tables_that_raw_lacks() {
    let settings = settings(&temp_root("status-missing"));
    let manifest = manifest(vec![table("gold.sales.shops", None, None, 0)]);
    let missing = |table: &str, code: Option<&str>| MissingTable {
        table: table.to_owned(),
        failing_since: Timestamp::from_unix_nanos(0),
        code: code.map(str::to_owned),
    };
    let checked = Checked {
        manifest: &manifest,
        breaches: &BTreeMap::new(),
        now: Timestamp::from_unix_nanos(NOW),
        raw_completed_at: Some(Timestamp::from_unix_nanos(1_000_000)),
        missing: &[
            missing("raw.rates", Some("MG-0408")),
            missing("raw.stock", None),
        ],
    };
    let document = status(&database(), &FILES, &settings, &checked).unwrap();
    let since = "1970-01-01T00:00:00.000Z";
    assert_eq!(
        document.value()["missing_tables"],
        json!([
            {"table": "raw.rates", "failing_since": since, "code": "MG-0408"},
            {"table": "raw.stock", "failing_since": since},
        ])
    );
    let completed = &document.value()["raw_completed_at"];
    assert_eq!(completed, "1970-01-01T00:00:00.001Z");
}

#[cfg(test)]
/// The entry of `value` as a manifest table.
fn entry(value: Value) -> Table {
    serde_json::from_value(value).unwrap()
}

#[test]
fn mg_req_1121_publication_health_is_stale_degraded_or_healthy() {
    let old = Some("2026-11-22T20:00:00.000Z");
    let reason = breach_reason("2026-11-22T20:00:00.000Z", "1h");
    let stale = publication_health(&entry(table("t", old, Some("1h"), 2)), Some(&reason));
    assert_eq!(stale.status, HealthStatus::Stale);
    assert_eq!(
        stale.reason.as_deref(),
        Some("inputs last checked 2026-11-22T20:00:00.000Z, older than 1h; 2 tests warned")
    );
    let degraded = publication_health(&entry(table("t", old, Some("1d"), 1)), None);
    assert_eq!(degraded.status, HealthStatus::Degraded);
    assert_eq!(degraded.reason.as_deref(), Some("1 tests warned"));
    let mut inherited = entry(table("t", None, None, 0));
    inherited.quality.status = QualityStatus::Warned;
    let inherited = publication_health(&inherited, None);
    assert_eq!(inherited.status, HealthStatus::Degraded);
    assert_eq!(inherited.reason.as_deref(), Some("0 tests warned"));
    let healthy = publication_health(&entry(table("t", old, Some("1d"), 0)), None);
    assert_eq!(healthy.status, HealthStatus::Healthy);
    assert_eq!(healthy.reason, None);
}
