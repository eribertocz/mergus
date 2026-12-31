//! What a table had in the manifest the pointer named at a time, with the quality and the
//! source loads of its run while retention keeps them (MG-REQ-1123).

#[cfg(test)]
use crate::common;

use common::{FILES, database, reopen, settings, temp_root};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::{Audited, OpsStore, audit_at};
use mergus_ports::{SqlText, SqlValue, sql};
use serde_json::{Value, json};

/// The run that published the manifest.
const PUBLISHER: &str = "0af7651916cd43dd8448eb211c80319c";

/// The load of `erp.orders` the publishing run read.
const LOAD: &str = "5bf92f3577b34da6a3ce929d0e0e4736";

/// A later load of `erp.orders`, after the publishing run started.
const LATE_LOAD: &str = "7bf92f3577b34da6a3ce929d0e0e4736";

#[cfg(test)]
/// The manifest of `PUBLISHER` in `prod`, which holds `gold.sales.orders`.
fn manifest() -> MergusManifest {
    serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "prod",
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "42"},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": "42"},
        "published_at": "2026-11-22T10:00:05.000Z", "readable_until": "2026-11-29T10:00:05.000Z",
        "catalogs": [],
        "tables": [{
            "name": "gold.sales.orders", "physical": "orders__1", "level": "A",
            "engine": "ducklake", "location": "gold", "encrypted": false, "live": false,
            "freshness": {"data_as_of": "2026-11-22T09:30:00.000Z", "fresh": "1h"},
            "pin": {"kind": "ducklake_snapshot", "snapshot_id": "12"}, "data_version": "12",
            "quality": {"status": "warned", "passed": 1, "warned": 1, "failed": 0},
            "health": {"status": "healthy"},
        }],
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": PUBLISHER, "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap()
}

#[cfg(test)]
/// Runs `sql` with `params` against `store`.
fn execute(store: &mut OpsStore, sql: &SqlText, params: &[&str]) {
    let params: Vec<SqlValue> = params
        .iter()
        .map(|value| SqlValue::Text((*value).to_owned()))
        .collect();
    store.execute(sql, &params).unwrap();
}

// size: one history: the rows of each table that the audit joins
#[cfg(test)]
/// The history of the publishing run: its `runs` row, its lineage, the quality of
/// `orders` and of another model, and the loads of `erp.orders`.
fn history(store: &mut OpsStore) {
    execute(
        store,
        &sql!(
            "INSERT INTO {into} (run_id, command, environment, started_at, status, manifest_id) \
         VALUES (?, 'run', 'prod', CAST('2026-11-22 10:00:00' AS TIMESTAMP), 'succeeded', \
         '00f067aa0ba902b7a3ce929d0e0e4736')",
            into = common::table("runs")
        ),
        &[PUBLISHER],
    );
    execute(
        store,
        &sql!(
            "INSERT INTO {into} VALUES (?, 'gold.sales.orders', NULL, 'raw.orders', NULL, \
         CAST('2026-11-22 10:00:00' AS TIMESTAMP))",
            into = common::table("lineage")
        ),
        &[PUBLISHER],
    );
    for (model, test, status, failing) in [
        ("gold.sales.orders", "unique_id", "warned", "3"),
        ("gold.sales.orders", "not_null_id", "passed", "0"),
        ("gold.sales.shops", "not_null_id", "failed", "9"),
    ] {
        execute(
            store,
            &sql!(
                "INSERT INTO {into} VALUES (?, ?, ?, 'builtin', ?, CAST(? AS BIGINT), NULL, \
             CAST('2026-11-22 10:00:03' AS TIMESTAMP))",
                into = common::table("quality")
            ),
            &[PUBLISHER, model, test, status, failing],
        );
    }
    for (run, finished, rows) in [
        (LOAD, "2026-11-22 09:30:00", "120"),
        (LATE_LOAD, "2026-11-22 10:30:00", "130"),
    ] {
        execute(
            store,
            &sql!(
                "INSERT INTO {into} (run_id, source, table_name, mode, rows, status, started_at, \
             finished_at) SELECT ?, 'erp', 'orders', 'full', CAST(? AS BIGINT), 'succeeded', \
             f, f FROM (SELECT CAST(? AS TIMESTAMP) AS f)",
                into = common::table("loads")
            ),
            &[run, rows, finished],
        );
    }
}

#[cfg(test)]
/// The `mergus_audit_at` document of `gold.sales.orders` against the ops tables of `root`.
fn audited(root: &std::path::Path, withdrawn: bool) -> Value {
    let manifest = manifest();
    let of = ("erp".to_owned(), "orders".to_owned());
    let loaded = std::collections::BTreeMap::from([("raw.orders".to_owned(), of)]);
    let audited = Audited {
        manifest: &manifest,
        loaded: &loaded,
        withdrawn,
        entry: &manifest.tables[0],
    };
    audit_at(&database(), &FILES, &settings(root), &audited)
        .unwrap()
        .value()
        .clone()
}

/// The head of every document: the manifest and the entry of `gold.sales.orders`.
fn expected(withdrawn: bool, retained: bool, quality: Value, loads: Value) -> Value {
    json!({
        "contract": "mergus_audit_at", "contract_version": 1, "environment": "prod",
        "table": "gold.sales.orders", "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736",
        "published_at": "2026-11-22T10:00:05.000Z", "withdrawn": withdrawn,
        "entry": {
            "physical": "orders__1", "data_version": "12",
            "freshness": {"data_as_of": "2026-11-22T09:30:00.000Z", "fresh": "1h"},
            "quality": {"status": "warned", "passed": 1, "warned": 1, "failed": 0},
            "health": {"status": "healthy"},
        },
        "retained": retained, "quality": quality, "loads": loads,
    })
}

#[test]
fn mg_req_1123_audit_at_time_reads_quality_and_loads_of_the_run() {
    let root = temp_root("audit_at");
    history(&mut reopen(&root));
    let quality = json!([
        {"test": "not_null_id", "kind": "builtin", "status": "passed", "failing_rows": 0,
         "recorded_at": "2026-11-22T10:00:03.000Z"},
        {"test": "unique_id", "kind": "builtin", "status": "warned", "failing_rows": 3,
         "recorded_at": "2026-11-22T10:00:03.000Z"},
    ]);
    let loads = json!([{"table": "raw.orders", "run_id": LOAD,
                        "finished_at": "2026-11-22T09:30:00.000Z", "rows": 120}]);
    assert_eq!(audited(&root, true), expected(true, true, quality, loads));
}

#[test]
fn mg_req_1123_audit_at_time_does_not_invent_what_retention_removed() {
    let root = temp_root("audit_at_expired");
    assert_eq!(
        audited(&root, false),
        expected(false, false, json!([]), json!([]))
    );
    let mut store = reopen(&root);
    history(&mut store);
    execute(
        &mut store,
        &sql!(
            "DELETE FROM {into} WHERE run_id = ?",
            into = common::table("runs")
        ),
        &[PUBLISHER],
    );
    drop(store);
    assert_eq!(
        audited(&root, false),
        expected(false, false, json!([]), json!([]))
    );
}
