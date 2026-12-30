//! MG-REQ-1221: `mergus diff` compares the current manifests of two environments in six
//! sections, reading each pinned table on the real DuckDB. The test returns at once when the
//! extension `ducklake` is not cached and cannot be downloaded, except in CI (`CI` set),
//! where that fails it.

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_adapter_ducklake::{STORE, manifest_location, store_catalog};
use mergus_catalog::{CatalogStore, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{DiffError, DiffPorts, DiffProject, diff};
use mergus_load::CatalogSecrets;
use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, Extension, FileSystem, PortError,
    SqlText, SqlValue, Timestamp, quote_qualified, sql,
};
use mergus_project::read_configuration;
use mergus_sim::{SimEnvironment, SimKeychain};
use serde_json::{Value, json};

/// `staging` shares the store of `prod` (MG-REQ-0532.2).
const PROJECT: &str = "name = \"sales\"\n[environments.staging]\n[environments.dev]\n";

/// The manifest of `prod`, which `staging` was validated against.
pub(crate) const PROD_MANIFEST: &str = "00f067aa0ba902b7a3ce929d0e0e4736";

/// The run that published `prod`, and the one that published `staging`.
const PROD_RUN: &str = "0af7651916cd43dd8448eb211c80319c";
const STAGING_RUN: &str = "1bf7651916cd43dd8448eb211c80319c";

/// The Ossie model hash of each manifest.
const PROD_HASH: &str = "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
const STAGING_HASH: &str =
    "sha256:60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752";

/// The logical type of a 32-bit signed integer, as canonical JSON.
const INTEGER: &str = "{\"bits\":32,\"kind\":\"integer\",\"signed\":true}";

/// The real database, or `None` outside CI when `ducklake` cannot be downloaded.
pub(crate) fn database() -> Option<RealDatabase> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let database = RealDatabase::new(&RealEnvironment.cache_dir()?);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    match connection.load_extension(Extension::DuckLake) {
        Ok(()) => Some(database),
        Err(error @ PortError::ExtensionUnavailable { .. }) => {
            assert!(!in_ci, "{error}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// A new project under the target directory of the tests.
pub(crate) fn project() -> PathBuf {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-cycle-diff");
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

/// Writes the tables of both manifests into the store and returns its snapshot.
pub(crate) fn write_tables(database: &RealDatabase, catalog: &DuckLakeCatalog) -> String {
    RealFileSystem
        .create_dir_all(Path::new(&catalog.data_path))
        .unwrap();
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection
        .attach_ducklake(catalog, &mergus_ports::DuckLakeAccess::default())
        .unwrap();
    for statement in [
        "CREATE SCHEMA mergus_store.gold",
        "CREATE TABLE mergus_store.gold.\"orders__aaaa\" AS SELECT * FROM (VALUES \
         (1, 10, 100), (2, 20, 200), (3, 30, 300)) AS t(id, amount, salary)",
        "CREATE TABLE mergus_store.gold.\"orders__bbbb\" AS SELECT * FROM (VALUES \
         (1, 10, 100, 5), (2, 20, 200, 6), (3, 30, 300, 7), (4, NULL, 400, 8)) \
         AS t(id, amount, salary, note)",
        "CREATE TABLE mergus_store.gold.\"shops__cccc\" AS SELECT 1 AS id",
        "CREATE TABLE mergus_store.gold.\"items__dddd\" AS SELECT 7 AS id",
    ] {
        connection
            .execute(&SqlText::external(statement), &[])
            .unwrap();
    }
    let batches = connection
        .query_arrow(
            &sql!("SELECT max(snapshot_id) FROM ducklake_snapshots(?)"),
            &[SqlValue::Text(STORE.to_owned())],
        )
        .unwrap();
    batches[0]
        .column(0)
        .as_primitive::<Int64Type>()
        .value(0)
        .to_string()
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

/// The name that a statement writes the table `name` of operations by.
fn written(name: &str) -> SqlText {
    quote_qualified(&["operations", "main", name])
}

/// The operations of the project at `root`.
fn operations(root: &Path) -> OpsSettings {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let project = Some(&configuration.project.value);
    OpsSettings::new(OpsPlace::in_project(root), root.join("work"), project)
}

/// Records the tests and steps of both runs in the operations of `settings`.
fn record_ops(database: &RealDatabase, settings: &OpsSettings) {
    let mut store = OpsStore::open(database, &RealFileSystem, settings, &RealClock::new()).unwrap();
    let text = |value: &str| SqlValue::Text(value.to_owned());
    for (run, model, test, status) in [
        (PROD_RUN, "orders", "not_null_id", "passed"),
        (STAGING_RUN, "orders", "not_null_id", "failed"),
        (STAGING_RUN, "items", "unique_id", "passed"),
        (STAGING_RUN, "shops", "unique_id", "passed"),
    ] {
        let values = [text(run), text(model), text(test), text(status)];
        store
            .execute(
                &sql!(
                    "INSERT INTO {into} VALUES (?, ?, ?, 'test', ?, NULL, NULL, \
                 TIMESTAMP '2026-11-22 20:00:00')",
                    into = written("quality")
                ),
                &values,
            )
            .unwrap();
    }
    for (model, duration) in [("orders", 1000), ("items", 250), ("shops", 5000)] {
        let values = [
            text(STAGING_RUN),
            text(model),
            text(model),
            SqlValue::Integer(duration),
        ];
        store
            .execute(
                &sql!(
                    "INSERT INTO {into} (run_id, step_id, model, engine, status, duration_ms, \
                 started_at) VALUES (?, ?, ?, 'duckdb', 'success', ?, \
                 TIMESTAMP '2026-11-22 20:00:00')",
                    into = written("steps")
                ),
                &values,
            )
            .unwrap();
    }
}

/// The document `mergus diff <from> <to>` gives in `root`.
fn compare(database: &RealDatabase, root: &Path, from: &str, to: &str) -> Result<Value, DiffError> {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let ops = operations(root);
    let (environment, keychain) = (
        SimEnvironment::new([] as [(&str, &str); 0], None),
        SimKeychain::new(),
    );
    let models: BTreeMap<String, String> = ["orders", "shops", "items"]
        .into_iter()
        .map(|model| (format!("gold.sales.{model}"), model.to_owned()))
        .collect();
    let ports = DiffPorts {
        files: &RealFileSystem,
        database,
        secrets: &CatalogSecrets {
            environment: &environment,
            keychain: &keychain,
            clock: Arc::new(RealClock::new()),
            witness: None,
        },
        ops_database: database,
    };
    let project = DiffProject {
        root,
        configuration: &configuration,
        ops: &ops,
        models: &models,
    };
    diff(&ports, &project, from, to).map(|document| document.value().clone())
}

/// The document `mergus diff prod staging` gives: `salary` is labelled, so never summed;
/// `note` is only in `staging`.
fn expected() -> Value {
    let rows = |count: i64, amount: &str, id: &str| {
        json!({"row_count": count, "sums": [
            {"column": "amount", "sum": amount}, {"column": "id", "sum": id},
        ]})
    };
    json!({
        "contract": "mergus_diff",
        "contract_version": 1,
        "from": {"environment": "prod", "manifest_id": PROD_MANIFEST},
        "to": {"environment": "staging", "manifest_id": "11f067aa0ba902b7a3ce929d0e0e4736"},
        "models": [
            {"name": "gold.sales.items", "class": "added"},
            {"name": "gold.sales.orders", "class": "breaking"},
        ],
        "schema": [
            {"table": "gold.sales.items", "column": "id", "change": "added",
             "to": {"logical_type": INTEGER, "nullable": false}},
            {"table": "gold.sales.orders", "column": "amount", "change": "changed",
             "from": {"logical_type": INTEGER, "nullable": false},
             "to": {"logical_type": INTEGER, "nullable": true}},
            {"table": "gold.sales.orders", "column": "note", "change": "added",
             "to": {"logical_type": INTEGER, "nullable": false}},
        ],
        "schema_gate": {
            "from_model_hash": PROD_HASH, "to_model_hash": STAGING_HASH, "differs": true,
        },
        "rows": [
            {"table": "gold.sales.items", "to": {"row_count": 1, "sums": []}},
            {"table": "gold.sales.orders",
             "from": rows(3, "60", "6"), "to": rows(4, "60", "10")},
        ],
        "tests": [
            {"model": "gold.sales.items", "test": "unique_id", "to_status": "passed"},
            {"model": "gold.sales.orders", "test": "not_null_id",
             "from_status": "passed", "to_status": "failed"},
        ],
        "cost": {"shared": 1, "others": 2, "duration_ms": 1250},
    })
}

#[test]
fn mg_req_1221_diff_sections() {
    let Some(database) = database() else {
        return;
    };
    let root = project();
    let (catalog, location) = store(&root);
    let snapshot = write_tables(&database, &catalog);
    publish_both(&root, &location, &snapshot);
    record_ops(&database, &operations(&root));
    let store_files = |root: &Path| {
        let mut found = RealFileSystem.list_dir(&root.join("warehouse")).unwrap();
        // The log that SQLite keeps beside its file while it is open.
        found.retain(|path| !path.to_string_lossy().contains("sqlite-"));
        found.sort();
        found
    };
    let before = store_files(&root);

    let document = compare(&database, &root, "prod", "staging").unwrap();
    assert_eq!(document, expected());
    // MG-REQ-1221.1: it changes nothing.
    assert_eq!(store_files(&root), before);

    // MG-REQ-1229: an environment that never published stops it.
    let never = compare(&database, &root, "prod", "dev").unwrap_err();
    assert_eq!(
        never,
        DiffError::NeverPublished {
            environment: "dev".to_owned()
        }
    );
}
