//! MG-REQ-1121 and MG-REQ-1229: `mergus status` and an environment that never published.

use std::path::Path;

use mergus_catalog::{Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use serde_json::{Value, json};

use crate::tests::{Outcome, ROOT, START, Setup, project};

/// The gold of `prod`.
const GOLD: &str = "/srv/gold";

/// A project whose `prod` gold is [`GOLD`], with the environment `staging`, and the gold
/// model `orders` published as `gold.sales.orders`.
fn files() -> SimFileSystem {
    project(&[
        (
            "code/project.toml",
            "name = \"sales\"\n[warehouse]\nlocation = \"/srv/gold\"\n\
             [environments.staging]\nwarehouse = { location = \"/srv/st\" }\n",
        ),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/gold/sales/orders.sql", "SELECT 1 AS id"),
    ])
}

/// The entry of the table `name`, data as of `data_as_of` with the target `1h`, and
/// `warned` tests warned.
fn table(name: &str, data_as_of: &str, warned: i64) -> Value {
    let quality = if warned > 0 { "warned" } else { "passed" };
    json!({
        "name": name, "physical": format!("{name}__1"), "level": "A", "engine": "ducklake",
        "location": GOLD, "encrypted": false, "live": false,
        "freshness": {"data_as_of": data_as_of, "fresh": "1h"},
        "pin": {"kind": "live"},
        "quality": {"status": quality, "passed": 1, "warned": warned, "failed": 0},
        "health": {"status": "healthy"},
    })
}

/// Publishes in `prod` a manifest of the tables `orders`, stale and warned, and `shops`.
pub(in crate::tests) fn publish(files: &SimFileSystem) -> String {
    let id = "00f067aa0ba902b7a3ce929d0e0e4736";
    let manifest: MergusManifest = serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": id, "environment": "prod",
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "published_at": "2026-11-22T20:00:00.000Z", "readable_until": "2026-11-29T20:00:00.000Z",
        "catalogs": [],
        "tables": [
            table("gold.sales.shops", "2026-11-22T23:00:00.000Z", 0),
            table("gold.sales.orders", "2026-11-22T20:00:00.000Z", 2),
        ],
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": "0af7651916cd43dd8448eb211c80319c", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    let sealed = seal(manifest, None).unwrap();
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let publication = Publication {
        schema: Some(b"{}"),
        state: b"{}",
        manifest: &sealed,
        moved_at: Timestamp::from_unix_nanos(START),
        clock: &clock,
    };
    // A catalog written by this binary carries its state version (MG-REQ-1541.1).
    let catalog = crate::tests::store_of(files);
    catalog.mark_state().unwrap();
    catalog.publish(&publication).unwrap();
    id.to_owned()
}

/// Runs `mergus <args>` in the project of `files`.
fn status(files: &SimFileSystem, args: &[&str]) -> Outcome {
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

#[test]
fn mg_req_1229_never_published_environment_stops() {
    let files = files();
    publish(&files);
    let outcome = status(&files, &["status", "--env", "staging", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], "MG-1206");
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(message.contains("`staging`"), "{message}");
    assert!(!files.exists(Path::new("/srv/st")).unwrap());
    let human = status(&files, &["status", "--env", "staging"]);
    assert_eq!(human.exit, 1, "{human:?}");
    assert!(human.stderr.contains("MG-1206"), "{human:?}");
    assert_eq!(human.stdout, "");
}

/// MG-REQ-1347.3: a document people read as text is an answer, which `--quiet` hides.
#[test]
fn mg_req_1347_3_a_quiet_status_shows_nothing() {
    let files = files();
    publish(&files);
    let outcome = status(&files, &["status", "--quiet"]);
    assert_eq!(
        (outcome.exit, outcome.stdout.as_str()),
        (0, ""),
        "{outcome:?}"
    );
}

#[test]
fn mg_req_1121_status_lists_every_table_with_its_state() {
    let files = files();
    let id = publish(&files);
    let outcome = status(&files, &["status"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    // From phase 0.8 the freshness of a table is its breach (MG-REQ-0732.1), judged from the
    // loads of its raw inputs, not from `data_as_of`: this project loads none.
    assert_eq!(
        outcome.stdout,
        "This project has no metrics: it publishes its tables alone, without Menura; to add \
         metrics, put an Ossie model in `ossie/`.\n\
         gold.sales.orders  warning  2 tests warned\n\
         gold.sales.shops   healthy\n"
    );
    let json = status(&files, &["status", "--json"]);
    assert_eq!(json.exit, 0, "{json:?}");
    let document: Value = serde_json::from_str(json.stdout.trim_end()).unwrap();
    assert_eq!(json.stdout.lines().count(), 1, "{json:?}");
    assert_eq!(
        document,
        json!({
            "contract": "mergus_status",
            "contract_version": 1,
            "environment": "prod",
            "manifest_id": id,
            "checked_at": "2026-11-22T23:15:14.123Z",
            "tables": [
                {"name": "gold.sales.orders", "state": "warning", "reasons": ["2 tests warned"]},
                {"name": "gold.sales.shops", "state": "healthy", "reasons": []},
            ],
        })
    );
}
