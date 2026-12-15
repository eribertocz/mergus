//! The lineage of a model or a column, with the version each node came from (MG-REQ-1122).

#[cfg(test)]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{FILES, database, reopen, settings, temp_root};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::{Direction, Lineage, OpsStore, Traced, lineage};
use mergus_ports::SqlValue;
use serde_json::{Value, json};

/// The run that published the manifest; it rebuilt `orders` and `scores`.
const PUBLISHER: &str = "0af7651916cd43dd8448eb211c80319c";

/// An earlier run that built `revenue`, kept by the manifest.
const EARLIER: &str = "1bf92f3577b34da6a3ce929d0e0e4736";

/// A run after the publication, whose lineage the manifest does not read.
const LATER: &str = "2bf92f3577b34da6a3ce929d0e0e4736";

/// A run of another environment.
const ELSEWHERE: &str = "3bf92f3577b34da6a3ce929d0e0e4736";

/// The load of `erp.orders` the publishing run read.
const LOAD: &str = "5bf92f3577b34da6a3ce929d0e0e4736";

/// The load of `crm.leads` the publishing run read.
const LEADS: &str = "6bf92f3577b34da6a3ce929d0e0e4736";

/// A later load of `erp.orders`, after the publishing run started.
const LATE_LOAD: &str = "7bf92f3577b34da6a3ce929d0e0e4736";

/// The note of a column of a model built by a Polars step (MG-REQ-1122.4).
const POLARS_NOTE: &str = "column lineage not available for Polars steps";

#[cfg(test)]
/// The entry of the table `name` at the data version `version`.
fn table(name: &str, version: &str) -> Value {
    json!({
        "name": name, "physical": format!("{name}__1"), "level": "A", "engine": "ducklake",
        "location": "gold", "encrypted": false, "live": false, "freshness": {},
        "pin": {"kind": "ducklake_snapshot", "snapshot_id": version}, "data_version": version,
        "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
        "health": {"status": "healthy"},
    })
}

#[cfg(test)]
/// The manifest of `PUBLISHER` in `prod`.
fn manifest() -> MergusManifest {
    serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "prod",
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "42"},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": "42"},
        "published_at": "2026-11-22T10:00:05.000Z", "readable_until": "2026-11-29T10:00:05.000Z",
        "catalogs": [],
        "tables": [
            table("gold.sales.orders", "12"),
            table("gold.sales.revenue", "7"),
            table("scores", "3"),
        ],
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": PUBLISHER, "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap()
}

#[cfg(test)]
/// Inserts the `ops.runs` row of `run` in `environment`, started at `started_at`.
fn run(store: &mut OpsStore, run: &str, environment: &str, started_at: &str) {
    let params = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(environment.to_owned()),
        SqlValue::Text(started_at.to_owned()),
    ];
    store
        .execute(
            "INSERT INTO runs (run_id, command, environment, started_at, status) \
             VALUES (?, 'run', ?, CAST(? AS TIMESTAMP), 'succeeded')",
            &params,
        )
        .unwrap();
}

#[cfg(test)]
/// Inserts one `ops.lineage` row of `run`: `model.column` reads `input.input_column`.
fn edge(store: &mut OpsStore, run: &str, model: (&str, Option<&str>), input: (&str, Option<&str>)) {
    let text = |value: Option<&str>| value.map_or(SqlValue::Null, |v| SqlValue::Text(v.to_owned()));
    let params = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(model.0.to_owned()),
        text(model.1),
        SqlValue::Text(input.0.to_owned()),
        text(input.1),
    ];
    store
        .execute(
            "INSERT INTO lineage VALUES (?, ?, ?, ?, ?, CAST('2026-11-22 10:00:00' AS TIMESTAMP))",
            &params,
        )
        .unwrap();
}

#[cfg(test)]
/// Inserts one `ops.loads` row.
fn load(
    store: &mut OpsStore,
    run: &str,
    table: (&str, &str),
    status: &str,
    finished: &str,
    rows: i64,
) {
    let params = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(table.0.to_owned()),
        SqlValue::Text(table.1.to_owned()),
        SqlValue::Integer(rows),
        SqlValue::Text(status.to_owned()),
        SqlValue::Text(finished.to_owned()),
    ];
    store
        .execute(
            "INSERT INTO loads (run_id, source, table_name, mode, rows, status, started_at, \
             finished_at) SELECT ?, ?, ?, 'full', ?, ?, f, f \
             FROM (SELECT CAST(? AS TIMESTAMP) AS f)",
            &params,
        )
        .unwrap();
}

#[cfg(test)]
/// The ops tables of the runs around the publication.
fn history(root: &Path) {
    let mut store = reopen(root);
    run(&mut store, EARLIER, "prod", "2026-11-22 08:00:00");
    run(&mut store, PUBLISHER, "prod", "2026-11-22 10:00:00");
    run(&mut store, LATER, "prod", "2026-11-22 12:00:00");
    run(&mut store, ELSEWHERE, "dev", "2026-11-22 09:00:00");
    for run in [EARLIER, PUBLISHER] {
        edge(
            &mut store,
            run,
            ("orders", Some("id")),
            ("raw.erp__orders", Some("id")),
        );
        edge(
            &mut store,
            run,
            ("orders", Some("amount")),
            ("raw.erp__orders", Some("total")),
        );
    }
    edge(
        &mut store,
        EARLIER,
        ("revenue", Some("amount")),
        ("orders", Some("amount")),
    );
    edge(
        &mut store,
        LATER,
        ("revenue", Some("amount")),
        ("raw.erp__refunds", Some("x")),
    );
    edge(
        &mut store,
        ELSEWHERE,
        ("revenue", Some("amount")),
        ("raw.erp__other", Some("x")),
    );
    edge(&mut store, PUBLISHER, ("scores", None), ("orders", None));
    edge(
        &mut store,
        PUBLISHER,
        ("scores", None),
        ("raw.crm__leads", None),
    );
    let erp = ("erp", "orders");
    load(
        &mut store,
        LOAD,
        erp,
        "succeeded",
        "2026-11-22 09:30:00",
        120,
    );
    load(
        &mut store,
        "8bf92f3577b34da6a3ce929d0e0e4736",
        erp,
        "failed",
        "2026-11-22 09:45:00",
        0,
    );
    load(
        &mut store,
        LATE_LOAD,
        erp,
        "succeeded",
        "2026-11-22 10:30:00",
        130,
    );
    load(
        &mut store,
        LEADS,
        ("crm", "leads"),
        "succeeded",
        "2026-11-22 07:00:00",
        7,
    );
}

#[cfg(test)]
/// The lineage of `model.column` in `direction`, against the history of `root`.
fn traced(root: &Path, model: &str, column: Option<&str>, direction: Direction) -> Lineage {
    let manifest = manifest();
    let models: BTreeMap<String, String> = [
        ("gold.sales.orders", "orders"),
        ("gold.sales.revenue", "revenue"),
    ]
    .into_iter()
    .map(|(table, model)| (table.to_owned(), model.to_owned()))
    .collect();
    let polars = BTreeSet::from(["scores".to_owned()]);
    let traced = Traced {
        manifest: &manifest,
        models: &models,
        polars: &polars,
        model,
        column,
        direction,
    };
    lineage(&database(root), &FILES, &settings(root), &traced).unwrap()
}

#[cfg(test)]
/// The document of `lineage`.
fn document(lineage: Lineage) -> Value {
    match lineage {
        Lineage::Document(document) => document.value().clone(),
        Lineage::UnknownColumn(columns) => panic!("unknown column; columns: {columns:?}"),
    }
}

#[cfg(test)]
/// The head of a `prod` document in `direction` from `root`.
fn expected(direction: &str, root: &str, nodes: Value, edges: Value) -> Value {
    json!({
        "contract": "mergus_lineage", "contract_version": 1, "environment": "prod",
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "direction": direction,
        "root": root, "nodes": nodes, "edges": edges,
    })
}

#[test]
fn mg_req_1122_lineage_with_versions() {
    let root = temp_root("lineage");
    history(&root);
    let upstream = traced(&root, "revenue", Some("amount"), Direction::Upstream);
    let nodes = json!([
        {"id": "orders.amount", "kind": "model", "name": "orders", "column": "amount",
         "version": {"data_version": "12"}},
        {"id": "raw.erp__orders.total", "kind": "raw", "name": "raw.erp__orders",
         "column": "total", "version": {"run_id": LOAD,
         "finished_at": "2026-11-22T09:30:00.000Z", "rows": 120}},
        {"id": "revenue.amount", "kind": "model", "name": "revenue", "column": "amount",
         "version": {"data_version": "7"}},
    ]);
    let edges = json!([
        {"from": "orders.amount", "to": "revenue.amount"},
        {"from": "raw.erp__orders.total", "to": "orders.amount"},
    ]);
    assert_eq!(
        document(upstream),
        expected("upstream", "revenue.amount", nodes, edges)
    );
    let downstream = traced(&root, "orders", Some("amount"), Direction::Downstream);
    let nodes = json!([
        {"id": "orders.amount", "kind": "model", "name": "orders", "column": "amount",
         "version": {"data_version": "12"}},
        {"id": "revenue.amount", "kind": "model", "name": "revenue", "column": "amount",
         "version": {"data_version": "7"}},
        {"id": "scores", "kind": "model", "name": "scores", "version": {"data_version": "3"},
         "note": POLARS_NOTE},
    ]);
    let edges = json!([
        {"from": "orders.amount", "to": "revenue.amount"},
        {"from": "orders.amount", "to": "scores"},
    ]);
    assert_eq!(
        document(downstream),
        expected("downstream", "orders.amount", nodes, edges)
    );
}

#[test]
fn mg_req_1122_lineage_follows_polars_steps_at_table_level() {
    let root = temp_root("lineage-polars");
    history(&root);
    let upstream = traced(&root, "scores", Some("score"), Direction::Upstream);
    let nodes = json!([
        {"id": "orders", "kind": "model", "name": "orders", "version": {"data_version": "12"}},
        {"id": "raw.crm__leads", "kind": "raw", "name": "raw.crm__leads", "version":
         {"run_id": LEADS, "finished_at": "2026-11-22T07:00:00.000Z", "rows": 7}},
        {"id": "raw.erp__orders", "kind": "raw", "name": "raw.erp__orders", "version":
         {"run_id": LOAD, "finished_at": "2026-11-22T09:30:00.000Z", "rows": 120}},
        {"id": "scores.score", "kind": "model", "name": "scores", "column": "score",
         "version": {"data_version": "3"}, "note": POLARS_NOTE},
    ]);
    let edges = json!([
        {"from": "orders", "to": "scores.score"},
        {"from": "raw.crm__leads", "to": "scores.score"},
        {"from": "raw.erp__orders", "to": "orders"},
    ]);
    assert_eq!(
        document(upstream),
        expected("upstream", "scores.score", nodes, edges)
    );
}

#[test]
fn mg_req_1122_lineage_refuses_an_unknown_column() {
    let root = temp_root("lineage-column");
    history(&root);
    match traced(&root, "revenue", Some("amout"), Direction::Upstream) {
        Lineage::UnknownColumn(columns) => {
            assert_eq!(columns, BTreeSet::from(["amount".to_owned()]));
        }
        Lineage::Document(document) => panic!("a document: {}", document.value()),
    }
}
