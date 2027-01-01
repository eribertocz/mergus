//! A project on disk whose environments `prod` and `staging` both published, on the real DuckDB. A
//! test of `mergus-upkeep` uses it too.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{manifest_location, store_catalog};
use mergus_catalog::{CatalogStore, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::{RealClock, RealFileSystem};
use mergus_ports::{DuckLakeCatalog, FileSystem, Timestamp};
use mergus_project::read_configuration;
use serde_json::{Value, json};

/// `staging` shares the store of `prod` (MG-REQ-0532.2).
const PROJECT: &str = "name = \"sales\"\n[environments.staging]\n[environments.dev]\n";

/// The manifest of `prod`, which `staging` was validated against.
pub(crate) const PROD_MANIFEST: &str = "00f067aa0ba902b7a3ce929d0e0e4736";

/// The run that published `prod`, and the one that published `staging`.
pub(crate) const PROD_RUN: &str = "0af7651916cd43dd8448eb211c80319c";
pub(crate) const STAGING_RUN: &str = "1bf7651916cd43dd8448eb211c80319c";

/// The Ossie model hash of each manifest.
pub(crate) const PROD_HASH: &str =
    "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
pub(crate) const STAGING_HASH: &str =
    "sha256:60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752";

/// A new project under the target directory of the tests.
pub(crate) fn project() -> PathBuf {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "two-environments");
    let code = root.join("code");
    RealFileSystem.create_dir_all(&code).unwrap();
    RealFileSystem
        .write(&code.join("project.toml"), PROJECT.as_bytes())
        .unwrap();
    root
}

/// The store of the project at `root`, and the location its manifests give it.
pub(crate) fn store(root: &Path) -> (DuckLakeCatalog, String) {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let catalog = store_catalog(&configuration.warehouse(root), None).unwrap();
    let location = manifest_location(&catalog);
    (catalog, location)
}

/// A column of a `catalog_schema` relation.
fn column(name: &str, nullable: bool) -> Value {
    json!({
        "name": name, "nullable": nullable, "physical_type": "INTEGER",
        "logical_type": {"kind": "integer", "bits": 32, "signed": true},
    })
}

/// The entry of the table `name`, stored as `physical`, of definition `definition`, pinned at
/// `snapshot` of the catalog `location`, its column `salary` labelled.
fn table(name: &str, physical: &str, definition: char, location: &str, snapshot: &str) -> Value {
    json!({
        "name": name, "physical": physical,
        "definition": definition.to_string().repeat(64),
        "level": "A", "engine": "ducklake", "location": location, "encrypted": false,
        "data_version": snapshot, "data_token": snapshot, "live": false,
        "freshness": {}, "pin": {"kind": "ducklake_snapshot", "snapshot_id": snapshot},
        "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
        "health": {"status": "healthy"},
        "pii": [{"column": "salary", "labels": ["pii"]}],
    })
}

/// Publishes in `environment` the manifest `id` of `tables`, its `catalog_schema` of
/// `relations` stored at snapshot `document`.
#[expect(clippy::too_many_arguments, reason = "one manifest, member by member")]
fn publish(
    root: &Path,
    environment: &str,
    id: &str,
    run_id: &str,
    model_hash: &str,
    document: &str,
    catalog: (&str, &str),
    tables: Vec<Value>,
    relations: Value,
) {
    let (location, snapshot) = catalog;
    let manifest: MergusManifest = serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": id, "environment": environment,
        "base_manifest_id": (environment != "prod").then_some(PROD_MANIFEST),
        "schema_document_id": {"origin": "ducklake:sales", "snapshot": document},
        "state_document_id": {"origin": "ducklake:sales", "snapshot": document},
        "published_at": "2026-11-22T20:00:00.000Z", "readable_until": "2026-11-29T20:00:00.000Z",
        "catalogs": [{"engine": "ducklake", "location": location, "snapshot_id": snapshot}],
        "tables": tables, "model_hash": model_hash, "run_id": run_id,
        "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    let sealed = seal(manifest, None).unwrap();
    let schema = json!({"relations": relations}).to_string();
    let publication = Publication {
        schema: Some(schema.as_bytes()),
        state: b"{}",
        manifest: &sealed,
        moved_at: Timestamp::from_unix_nanos(0),
        clock: &RealClock::new(),
    };
    CatalogStore::local(&RealFileSystem, &root.join("mergus").join("published"))
        .publish(&publication)
        .unwrap();
}

/// The entries of `tables`, each its model's name and the letter of its definition and
/// physical table, all pinned at `catalog`.
fn entries(tables: &[(&str, char)], (location, snapshot): (&str, &str)) -> Vec<Value> {
    tables
        .iter()
        .map(|(model, letter)| {
            let name = format!("gold.sales.{model}");
            let physical = format!("gold.{model}__{}", letter.to_string().repeat(4));
            table(&name, &physical, *letter, location, snapshot)
        })
        .collect()
}

/// Publishes `prod` and `staging`: `orders` changes, `shops` is shared, `items` is new.
pub(crate) fn publish_both(root: &Path, location: &str, snapshot: &str) {
    let catalog = (location, snapshot);
    publish(
        root,
        "prod",
        PROD_MANIFEST,
        PROD_RUN,
        PROD_HASH,
        "1",
        catalog,
        entries(&[("orders", 'a'), ("shops", 'c')], catalog),
        json!([
            {"source": "gold.sales.orders", "columns": [
                column("id", false), column("amount", false), column("salary", false),
            ]},
            {"source": "gold.sales.shops", "columns": [column("id", false)]},
        ]),
    );
    publish(
        root,
        "staging",
        "11f067aa0ba902b7a3ce929d0e0e4736",
        STAGING_RUN,
        STAGING_HASH,
        "2",
        catalog,
        entries(&[("orders", 'b'), ("shops", 'c'), ("items", 'd')], catalog),
        json!([
            {"source": "gold.sales.orders", "columns": [
                column("id", false), column("amount", true), column("salary", false),
                column("note", false),
            ]},
            {"source": "gold.sales.shops", "columns": [column("id", false)]},
            {"source": "gold.sales.items", "columns": [column("id", false)]},
        ]),
    );
}
