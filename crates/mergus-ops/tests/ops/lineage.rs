//! The lineage of a model or a column, with the version each node came from (MG-REQ-1122).

#[cfg(test)]
use crate::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{FILES, database, reopen, settings, temp_root};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::{Direction, OpsStore, Traced, lineage};
use mergus_ports::{SqlValue, sql};
use serde_json::{Value, json};

/// The run that published the manifest; it rebuilt `orders` and `scores`.
const PUBLISHER: &str = "0af7651916cd43dd8448eb211c80319c";

/// An earlier run that built `revenue`, kept by the manifest.
const EARLIER: &str = "1bf92f3577b34da6a3ce929d0e0e4736";

/// A run after `EARLIER` that rebuilt `revenue` and failed before publishing.
const UNPUBLISHED: &str = "9bf92f3577b34da6a3ce929d0e0e4736";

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
/// Inserts the `runs` row of `run` in `environment`, started at `started_at`, that
/// published when `published`.
fn run(store: &mut OpsStore, run: &str, environment: &str, started_at: &str, published: bool) {
    let manifest = if published {
        SqlValue::Text(format!("m{run}"))
    } else {
        SqlValue::Null
    };
    let params = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(environment.to_owned()),
        SqlValue::Text(started_at.to_owned()),
        manifest,
    ];
    store
        .execute(
            &sql!(
                "INSERT INTO {into} (run_id, command, environment, started_at, status, manifest_id) \
             VALUES (?, 'run', ?, CAST(? AS TIMESTAMP), 'succeeded', ?)", into = common::table("runs")),
            &params,
        )
        .unwrap();
}

#[cfg(test)]
/// Inserts one `lineage` row of `run`: `model.column` reads `input.input_column`.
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
            &sql!("INSERT INTO {into} VALUES (?, ?, ?, ?, ?, CAST('2026-11-22 10:00:00' AS TIMESTAMP))", into = common::table("lineage")),
            &params,
        )
        .unwrap();
}

#[cfg(test)]
/// Inserts one `loads` row.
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
            &sql!(
                "INSERT INTO {into} (run_id, source, table_name, mode, rows, status, started_at, \
             finished_at) SELECT ?, ?, ?, 'full', ?, ?, f, f \
             FROM (SELECT CAST(? AS TIMESTAMP) AS f)",
                into = common::table("loads")
            ),
            &params,
        )
        .unwrap();
}

/// The runs: id, environment, start, and whether it published.
const RUNS: [(&str, &str, &str, bool); 5] = [
    (EARLIER, "prod", "2026-11-22 08:00:00", true),
    (UNPUBLISHED, "prod", "2026-11-22 09:00:00", false),
    (PUBLISHER, "prod", "2026-11-22 10:00:00", true),
    (LATER, "prod", "2026-11-22 12:00:00", true),
    (ELSEWHERE, "dev", "2026-11-22 09:00:00", true),
];

/// A model or an input table, and its column or `None`.
type End = (&'static str, Option<&'static str>);

/// The `lineage` rows: run, model column, input column.
const EDGES: [(&str, End, End); 10] = [
    (
        EARLIER,
        ("orders", Some("id")),
        ("raw.erp__orders", Some("id")),
    ),
    (
        EARLIER,
        ("orders", Some("amount")),
        ("raw.erp__orders", Some("total")),
    ),
    (
        PUBLISHER,
        ("orders", Some("id")),
        ("raw.erp__orders", Some("id")),
    ),
    (
        PUBLISHER,
        ("orders", Some("amount")),
        ("raw.erp__orders", Some("total")),
    ),
    (
        EARLIER,
        ("revenue", Some("amount")),
        ("orders", Some("amount")),
    ),
    (
        UNPUBLISHED,
        ("revenue", Some("amount")),
        ("raw.erp__bad", Some("x")),
    ),
    (
        LATER,
        ("revenue", Some("amount")),
        ("raw.erp__refunds", Some("x")),
    ),
    (
        ELSEWHERE,
        ("revenue", Some("amount")),
        ("raw.erp__other", Some("x")),
    ),
    (PUBLISHER, ("scores", None), ("orders", None)),
    (PUBLISHER, ("scores", None), ("raw.crm__leads", None)),
];

/// A `loads` row: run, source and table, status, end, rows.
type LoadRow = (
    &'static str,
    (&'static str, &'static str),
    &'static str,
    &'static str,
    i64,
);

/// The `loads` rows.
const LOADS: [LoadRow; 4] = [
    (
        LOAD,
        ("erp", "orders"),
        "succeeded",
        "2026-11-22 09:30:00",
        120,
    ),
    (
        "8bf92f3577b34da6a3ce929d0e0e4736",
        ("erp", "orders"),
        "failed",
        "2026-11-22 09:45:00",
        0,
    ),
    (
        LATE_LOAD,
        ("erp", "orders"),
        "succeeded",
        "2026-11-22 10:30:00",
        130,
    ),
    (
        LEADS,
        ("crm", "leads"),
        "succeeded",
        "2026-11-22 07:00:00",
        7,
    ),
];

#[cfg(test)]
/// The ops tables of the runs around the publication.
fn history(root: &Path) {
    let mut store = reopen(root);
    for (id, environment, started_at, published) in RUNS {
        run(&mut store, id, environment, started_at, published);
    }
    for (id, model, input) in EDGES {
        edge(&mut store, id, model, input);
    }
    for (id, table, status, finished, rows) in LOADS {
        load(&mut store, id, table, status, finished, rows);
    }
}

#[cfg(test)]
/// The lineage of `model.column` in `direction`, against the history of `root`.
fn traced(root: &Path, model: &str, column: Option<&str>, direction: Direction) -> Value {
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
    lineage(&database(root), &FILES, &settings(root), &traced)
        .unwrap()
        .value()
        .clone()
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
        upstream,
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
        downstream,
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
    assert_eq!(upstream, expected("upstream", "scores.score", nodes, edges));
}
