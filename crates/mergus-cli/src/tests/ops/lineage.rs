//! MG-REQ-1122: `mergus lineage` on the command line.

use mergus_catalog::{Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::Timestamp;
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use serde_json::{Value, json};

use crate::tests::{Outcome, ROOT, START, Setup, project};

/// The gold of `prod`.
const GOLD: &str = "/srv/gold";

/// The manifest published in `prod`.
const MANIFEST: &str = "00f067aa0ba902b7a3ce929d0e0e4736";

/// The `catalog_schema` of the manifest: the columns of `orders` and of `scores`.
const SCHEMA: &str = r#"{"relations": [
    {"source": "gold.sales.orders", "columns": [{"name": "amount"}, {"name": "id"}]},
    {"source": "gold.sales.scores", "columns": [{"name": "score"}]}
]}"#;

// size: one project, a file a line
/// A project whose `prod` gold is [`GOLD`], with the gold model `orders` published as
/// `gold.sales.orders`, the Polars model `scores` and the model `revenue`, and a manifest that holds `orders` at the
/// data version `12`.
fn files() -> SimFileSystem {
    let files = project(&[
        (
            "code/project.toml",
            "name = \"sales\"\n[warehouse]\nlocation = \"/srv/gold\"\n",
        ),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ncode: {duckdb: orders.sql}\n\
             columns: {amount: int32}\n",
        ),
        ("code/models/gold/sales/orders.sql", "SELECT 1 AS amount"),
        (
            "code/models/revenue.model.yaml",
            "pauta: 1\nname: intermediate.revenue\ninputs: {orders: gold.sales.orders}\n\
             code: {duckdb: revenue.sql}\ncolumns: {amount: int32}\n",
        ),
        ("code/models/revenue.sql", "SELECT amount FROM orders"),
        (
            "code/models/gold/sales/scores.model.yaml",
            "pauta: 1\nname: gold.sales.scores\ninputs: {orders: gold.sales.orders}\n\
             code: {python: {file: scores.py, function: scores}}\ncolumns: {amount: int32}\n",
        ),
        (
            "code/models/gold/sales/scores.py",
            "def scores(orders):\n    return orders\n",
        ),
    ]);
    let manifest: MergusManifest = serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": MANIFEST, "environment": "prod",
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "published_at": "2026-11-22T20:00:00.000Z", "readable_until": "2026-11-29T20:00:00.000Z",
        "catalogs": [{"engine": "ducklake", "location": GOLD, "snapshot_id": "12"}],
        "tables": [{
            "name": "gold.sales.orders", "physical": "orders__1", "level": "A",
            "engine": "ducklake", "location": GOLD, "encrypted": false, "live": false,
            "freshness": {}, "data_version": "12",
            "pin": {"kind": "ducklake_snapshot", "snapshot_id": "12"},
            "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
            "health": {"status": "healthy"},
        }],
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": "0af7651916cd43dd8448eb211c80319c", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    let sealed = seal(manifest, None).unwrap();
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let publication = Publication {
        schema: Some(SCHEMA.as_bytes()),
        state: b"{}",
        manifest: &sealed,
        moved_at: Timestamp::from_unix_nanos(START),
        clock: &clock,
    };
    // A catalog written by this binary carries its state version (MG-REQ-1541.1).
    let catalog = crate::tests::store_of(&files);
    catalog.mark_state().unwrap();
    catalog.publish(&publication).unwrap();
    files
}

/// Runs `mergus <args>` in the project of `files`.
fn mergus(files: &SimFileSystem, args: &[&str]) -> Outcome {
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &SimRandom::new(1),
        seed: 1,
        terminal: false,
        input: None,
    }
    .run()
}

/// The code of the one diagnostic of `outcome`, which ends with exit code 1.
fn refused(outcome: &Outcome) -> Value {
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    diagnostics[0].clone()
}

#[test]
fn mg_req_1122_lineage_needs_one_direction_and_a_known_model() {
    let files = files();
    let neither = refused(&mergus(&files, &["lineage", "gold.sales.orders", "--json"]));
    assert_eq!(neither["code"], "MG-1301");
    let both = [
        "lineage",
        "gold.sales.orders",
        "--upstream",
        "--downstream",
        "--json",
    ];
    assert_eq!(refused(&mergus(&files, &both))["code"], "MG-1301");
    let unknown = refused(&mergus(
        &files,
        &["lineage", "ordrs", "--upstream", "--json"],
    ));
    assert_eq!(unknown["code"], "MG-1102");
    let message = unknown["message"].as_str().unwrap();
    assert!(
        message.contains("`ordrs`") && message.contains("`gold.sales.orders`"),
        "{message}"
    );
}

#[test]
fn mg_req_1122_lineage_prints_a_tree_or_one_document() {
    let files = files();
    let human = mergus(
        &files,
        &["lineage", "gold.sales.orders.amount", "--upstream"],
    );
    assert_eq!(human.exit, 0, "{human:?}");
    assert_eq!(human.stdout, "gold.sales.orders.amount  data_version 12\n");
    let json = mergus(
        &files,
        &[
            "lineage",
            "gold.sales.orders.amount",
            "--downstream",
            "--json",
        ],
    );
    assert_eq!(json.exit, 0, "{json:?}");
    assert_eq!(json.stdout.lines().count(), 1, "{json:?}");
    let document: Value = serde_json::from_str(json.stdout.trim_end()).unwrap();
    assert_eq!(
        document,
        json!({
            "contract": "mergus_lineage", "contract_version": 1, "environment": "prod",
            "manifest_id": MANIFEST, "direction": "downstream", "root": "gold.sales.orders.amount",
            "nodes": [{"id": "gold.sales.orders.amount", "kind": "model", "name": "gold.sales.orders",
                       "column": "amount", "version": {"data_version": "12"}}],
            "edges": [],
        })
    );
}
