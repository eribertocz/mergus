//! The lineage of a model or a column, with the version each node came from (MG-REQ-1122).

#[cfg(test)]
use crate::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{FILES, database, reopen, settings, temp_root};
use mergus_contracts::generated::mergus_lineage_v1::NodeLineage;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, TableLineage};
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
const PYTHON_NOTE: &str = "column lineage not available for Python models";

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
            table("gold.sales.scores", "3"),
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
        ("gold.sales.orders", Some("id")),
        ("raw.orders", Some("id")),
    ),
    (
        EARLIER,
        ("gold.sales.orders", Some("amount")),
        ("raw.orders", Some("total")),
    ),
    (
        PUBLISHER,
        ("gold.sales.orders", Some("id")),
        ("raw.orders", Some("id")),
    ),
    (
        PUBLISHER,
        ("gold.sales.orders", Some("amount")),
        ("raw.orders", Some("total")),
    ),
    (
        EARLIER,
        ("gold.sales.revenue", Some("amount")),
        ("gold.sales.orders", Some("amount")),
    ),
    (
        UNPUBLISHED,
        ("gold.sales.revenue", Some("amount")),
        ("raw.bad", Some("x")),
    ),
    (
        LATER,
        ("gold.sales.revenue", Some("amount")),
        ("raw.refunds", Some("x")),
    ),
    (
        ELSEWHERE,
        ("gold.sales.revenue", Some("amount")),
        ("raw.other", Some("x")),
    ),
    (
        PUBLISHER,
        ("gold.sales.scores", None),
        ("gold.sales.orders", None),
    ),
    (PUBLISHER, ("gold.sales.scores", None), ("raw.leads", None)),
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
    let polars = BTreeSet::from(["gold.sales.scores".to_owned()]);
    // `raw.leads` has the name that the option `name` gives it (MG-REQ-0387.2).
    let table = |source: &str, table: &str| (source.to_owned(), table.to_owned());
    let loaded = BTreeMap::from([
        ("raw.orders".to_owned(), table("erp", "orders")),
        ("raw.leads".to_owned(), table("crm", "leads")),
    ]);
    let traced = Traced {
        trust: &BTreeMap::new(),
        manifest: &manifest,
        loaded: &loaded,
        polars: &polars,
        model,
        column,
        direction,
    };
    lineage(&database(), &FILES, &settings(root), &traced)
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
    let upstream = traced(
        &root,
        "gold.sales.revenue",
        Some("amount"),
        Direction::Upstream,
    );
    let nodes = json!([
        {"id": "gold.sales.orders.amount", "kind": "model", "name": "gold.sales.orders", "column": "amount",
         "version": {"data_version": "12"}},
        {"id": "gold.sales.revenue.amount", "kind": "model", "name": "gold.sales.revenue", "column": "amount",
         "version": {"data_version": "7"}},
        {"id": "raw.orders.total", "kind": "raw", "name": "raw.orders",
         "column": "total", "version": {"run_id": LOAD,
         "finished_at": "2026-11-22T09:30:00.000Z", "rows": 120}},
    ]);
    let edges = json!([
        {"from": "gold.sales.orders.amount", "to": "gold.sales.revenue.amount"},
        {"from": "raw.orders.total", "to": "gold.sales.orders.amount"},
    ]);
    assert_eq!(
        upstream,
        expected("upstream", "gold.sales.revenue.amount", nodes, edges)
    );
    let downstream = traced(
        &root,
        "gold.sales.orders",
        Some("amount"),
        Direction::Downstream,
    );
    let nodes = json!([
        {"id": "gold.sales.orders.amount", "kind": "model", "name": "gold.sales.orders", "column": "amount",
         "version": {"data_version": "12"}},
        {"id": "gold.sales.revenue.amount", "kind": "model", "name": "gold.sales.revenue", "column": "amount",
         "version": {"data_version": "7"}},
        {"id": "gold.sales.scores", "kind": "model", "name": "gold.sales.scores", "version": {"data_version": "3"},
         "note": PYTHON_NOTE},
    ]);
    let edges = json!([
        {"from": "gold.sales.orders.amount", "to": "gold.sales.revenue.amount"},
        {"from": "gold.sales.orders.amount", "to": "gold.sales.scores"},
    ]);
    assert_eq!(
        downstream,
        expected("downstream", "gold.sales.orders.amount", nodes, edges)
    );
}

#[test]
fn mg_req_1122_lineage_follows_polars_steps_at_table_level() {
    let root = temp_root("lineage-polars");
    history(&root);
    let upstream = traced(
        &root,
        "gold.sales.scores",
        Some("score"),
        Direction::Upstream,
    );
    let nodes = json!([
        {"id": "gold.sales.orders", "kind": "model", "name": "gold.sales.orders", "version": {"data_version": "12"}},
        {"id": "gold.sales.scores.score", "kind": "model", "name": "gold.sales.scores", "column": "score",
         "version": {"data_version": "3"}, "note": PYTHON_NOTE},
        {"id": "raw.leads", "kind": "raw", "name": "raw.leads", "version":
         {"run_id": LEADS, "finished_at": "2026-11-22T07:00:00.000Z", "rows": 7}},
        {"id": "raw.orders", "kind": "raw", "name": "raw.orders", "version":
         {"run_id": LOAD, "finished_at": "2026-11-22T09:30:00.000Z", "rows": 120}},
    ]);
    let edges = json!([
        {"from": "gold.sales.orders", "to": "gold.sales.scores.score"},
        {"from": "raw.leads", "to": "gold.sales.scores.score"},
        {"from": "raw.orders", "to": "gold.sales.orders"},
    ]);
    assert_eq!(
        upstream,
        expected("upstream", "gold.sales.scores.score", nodes, edges)
    );
}

/// A published table says what its manifest does, which it was made with, and another model what the
/// project does.
#[test]
fn mg_req_1129_5_each_node_says_how_far_its_lineage_is_trusted() {
    let root = temp_root("lineage-trust");
    history(&root);
    let mut manifest = manifest();
    manifest.tables[0].lineage = Some(TableLineage::Partial);
    manifest.tables[0].lineage_cause = Some("a name of two tables".to_owned());
    manifest.tables[1].lineage = Some(TableLineage::Complete);
    manifest
        .tables
        .retain(|table| table.name != "gold.sales.scores");
    let of_project = (NodeLineage::None, Some("it reads two tables".to_owned()));
    let trust = ["gold.sales.scores", "gold.sales.orders"]
        .map(|name| (name.to_owned(), of_project.clone()));
    let (trust, loaded, polars) = (BTreeMap::from(trust), BTreeMap::new(), BTreeSet::new());
    let traced = |model| {
        let traced = Traced {
            trust: &trust,
            manifest: &manifest,
            loaded: &loaded,
            polars: &polars,
            model,
            column: None,
            direction: Direction::Upstream,
        };
        let found = lineage(&database(), &FILES, &settings(&root), &traced).unwrap();
        let nodes = found.value()["nodes"].as_array().unwrap().clone();
        let node = nodes.into_iter().find(|node| node["name"] == json!(model));
        let node = node.unwrap();
        [&node["lineage"], &node["lineage_cause"]].map(Value::clone)
    };
    let orders = [json!("partial"), json!("a name of two tables")];
    assert_eq!(traced("gold.sales.orders"), orders);
    assert_eq!(
        traced("gold.sales.revenue"),
        [json!("complete"), json!(null)]
    );
    assert_eq!(
        traced("gold.sales.scores"),
        [json!("none"), json!("it reads two tables")]
    );
}
