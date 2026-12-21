//! MG-REQ-1221: `mergus diff <from> <to>` prints six sections in order, or with `--json` one
//! `mergus_diff` document alone, and exits 0 whatever the differences. Its tables are pinned
//! `live`, so no gold is attached; the runtime's own test reads pinned DuckLake tables.

use std::path::Path;

use mergus_catalog::{CatalogStore, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::RealDatabase;
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use serde_json::{Value, json};

use crate::tests::{MemoryOps, Outcome, ROOT, START, Setup, project};

/// The gold both environments share (decision 0104).
const GOLD: &str = "/srv/gold";

/// The Ossie model hash of both manifests.
const MODEL_HASH: &str = "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// A project whose environments `prod` and `staging` share [`GOLD`], with `dev` too.
fn files() -> SimFileSystem {
    project(&[(
        "project.toml",
        "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/srv/gold\"\n\
         [environments.staging]\ngold = { profile = \"local\", location = \"/srv/gold\" }\n\
         [environments.dev]\ngold = { profile = \"local\", location = \"/srv/gold\" }\n",
    )])
}

/// The entry of the table `name`, stored as `physical`, of definition `definition`.
fn table(name: &str, physical: &str, definition: char) -> Value {
    json!({
        "name": name, "physical": physical, "definition": definition.to_string().repeat(64),
        "level": "A", "engine": "ducklake", "location": GOLD, "encrypted": false, "live": false,
        "freshness": {}, "pin": {"kind": "live"},
        "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
        "health": {"status": "healthy"},
    })
}

/// A relation of a `catalog_schema` document whose columns are 32-bit integers.
fn relation(source: &str, columns: &[(&str, bool)]) -> Value {
    let columns: Vec<Value> = columns
        .iter()
        .map(|(name, nullable)| {
            json!({
                "name": name, "nullable": nullable, "physical_type": "INTEGER",
                "logical_type": {"kind": "integer", "bits": 32, "signed": true},
            })
        })
        .collect();
    json!({"source": source, "columns": columns})
}

/// Publishes in `environment` the manifest `id` of `tables`, its schema of `relations`.
fn publish(files: &SimFileSystem, environment: &str, id: &str, tables: Value, relations: Value) {
    let snapshot = if environment == "prod" { "1" } else { "2" };
    let manifest: MergusManifest = serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": id, "environment": environment,
        "schema_document_id": {"origin": "ducklake:sales", "snapshot": snapshot},
        "state_document_id": {"origin": "ducklake:sales", "snapshot": snapshot},
        "published_at": "2026-11-22T20:00:00.000Z", "readable_until": "2026-11-29T20:00:00.000Z",
        "catalogs": [], "tables": tables, "model_hash": MODEL_HASH,
        "run_id": "0af7651916cd43dd8448eb211c80319c", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    let sealed = seal(manifest, None).unwrap();
    let schema = json!({"relations": relations}).to_string();
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let publication = Publication {
        schema: Some(schema.as_bytes()),
        state: b"{}",
        manifest: &sealed,
        moved_at: Timestamp::from_unix_nanos(START),
        clock: &clock,
    };
    // A catalog written by this binary carries its state version (MG-REQ-1541.1).
    let catalog = CatalogStore::local(files, Path::new(GOLD));
    catalog.mark_state().unwrap();
    catalog.publish(&publication).unwrap();
}

/// Publishes `prod` with `orders`, then `staging`, where `orders` lost its column `amount`.
fn publish_both(files: &SimFileSystem) {
    publish(
        files,
        "prod",
        "00f067aa0ba902b7a3ce929d0e0e4736",
        json!([table("gold.sales.orders", "gold.sales.orders__aaaa", 'a')]),
        json!([relation(
            "gold.sales.orders",
            &[("id", false), ("amount", false)]
        )]),
    );
    publish(
        files,
        "staging",
        "11f067aa0ba902b7a3ce929d0e0e4736",
        json!([table("gold.sales.orders", "gold.sales.orders__bbbb", 'b')]),
        json!([relation("gold.sales.orders", &[("id", false)])]),
    );
}

/// Runs `mergus <args>` in the project of `files`.
fn diff(files: &SimFileSystem, args: &[&str]) -> Outcome {
    let database = MemoryOps(RealDatabase::new(Path::new("")));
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
    .run_with_database(&database)
}

#[test]
fn mg_req_1221_diff_sections_printed() {
    let files = files();
    publish_both(&files);
    let before = files.list_dir(Path::new(GOLD)).unwrap();
    let outcome = diff(&files, &["diff", "prod", "staging"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let integer = "{\"bits\":32,\"kind\":\"integer\",\"signed\":true}";
    assert_eq!(
        outcome.stdout,
        format!(
            "Models\n  gold.sales.orders  breaking\n\
             Schema\n  gold.sales.orders  amount  removed  {integer} -> -\n\
             Schema gate\n  from  {MODEL_HASH}\n  to  {MODEL_HASH}\n  the model hashes are equal\n\
             Rows\n  gold.sales.orders  - -> -\n\
             Tests\n  none\n\
             Cost\n  shared 0, others 1, recomputing the others took 0 ms\n"
        )
    );
    assert_eq!(files.list_dir(Path::new(GOLD)).unwrap(), before);

    let json = diff(&files, &["diff", "prod", "staging", "--json"]);
    assert_eq!(json.exit, 0, "{json:?}");
    assert_eq!(json.stdout.lines().count(), 1, "{json:?}");
    let document: Value = serde_json::from_str(json.stdout.trim_end()).unwrap();
    assert_eq!(document["contract"], "mergus_diff");
    assert_eq!(
        document["from"],
        json!({"environment": "prod", "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736"})
    );
    assert_eq!(
        document["models"],
        json!([{"name": "gold.sales.orders", "class": "breaking"}])
    );
    assert_eq!(document["rows"], json!([{"table": "gold.sales.orders"}]));
    assert_eq!(
        document["cost"],
        json!({"shared": 0, "others": 1, "duration_ms": 0})
    );
}

#[test]
fn mg_req_1221_diff_of_unknown_or_unpublished_environment_stops() {
    let files = files();
    publish_both(&files);
    let undeclared = diff(&files, &["diff", "prod", "qa", "--json"]);
    assert_eq!(undeclared.exit, 1, "{undeclared:?}");
    assert_eq!(undeclared.of("diagnostic")[0]["code"], "MG-1201");
    let never = diff(&files, &["diff", "dev", "prod", "--json"]);
    assert_eq!(never.exit, 1, "{never:?}");
    let diagnostics = never.of("diagnostic");
    assert_eq!(diagnostics[0]["code"], "MG-1206");
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(message.contains("`dev`"), "{message}");
}
