//! MG-REQ-1221: `mergus diff` compares the current manifests of two environments in six
//! sections, reading each pinned table on the real DuckDB. The test returns at once when the
//! extension `ducklake` is not cached and cannot be downloaded, except in CI (`CI` set),
//! where that fails it.

use std::path::Path;
use std::sync::Arc;

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_adapter_ducklake::STORE;
use mergus_load::CatalogSecrets;
use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, Extension, FileSystem, PortError,
    SqlText, SqlValue, quote_qualified, sql,
};
use mergus_project::read_configuration;
use mergus_sim::{SimEnvironment, SimKeychain};
use mergus_upkeep::{DiffError, DiffPorts, DiffProject, diff};
use serde_json::{Value, json};

use crate::two_environments::{
    PROD_HASH, PROD_MANIFEST, PROD_RUN, STAGING_HASH, STAGING_RUN, project, publish_both, store,
};

/// The logical type of a 32-bit signed integer, as canonical JSON.
const INTEGER: &str = "{\"bits\":32,\"kind\":\"integer\",\"signed\":true}";

/// The real database, or `None` outside CI when `ducklake` cannot be downloaded.
fn database() -> Option<RealDatabase> {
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

/// Writes the tables of both manifests into the store and returns its snapshot.
fn write_tables(database: &RealDatabase, catalog: &DuckLakeCatalog) -> String {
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
        (PROD_RUN, "gold.sales.orders", "not_null_id", "passed"),
        (STAGING_RUN, "gold.sales.orders", "not_null_id", "failed"),
        (STAGING_RUN, "gold.sales.items", "unique_id", "passed"),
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
    for (model, duration) in [
        ("gold.sales.orders", 1000),
        ("gold.sales.items", 250),
        ("gold.sales.shops", 5000),
    ] {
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
    let ports = DiffPorts {
        files: &RealFileSystem,
        database,
        secrets: &CatalogSecrets {
            environment: &environment,
            keychain: &keychain,
            clock: Arc::new(RealClock::new()),
            witness: None,
            writer: None,
        },
        ops_database: database,
    };
    let project = DiffProject {
        root,
        configuration: &configuration,
        ops: &ops,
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
