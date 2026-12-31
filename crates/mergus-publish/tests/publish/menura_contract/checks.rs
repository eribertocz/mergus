//! Every integrity check that Menura writes runs on the tables that the manifest pins
//! (MG-REQ-0234.3), and finds the rows that break it. The documents of the fixtures are those
//! that Menura 1.7.0 printed for the same projects, so that a machine without it runs them too.

use std::path::{Path, PathBuf};

use mergus_adapter::VersionRef;
use mergus_catalog::{EngineVersion, SchemaColumn, SchemaRelation, catalog_schema, document_id};
use mergus_menura::{IntegrityChecks, IntegrityInputs, Menura};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Environment,
    FileSystem, PortError, SqlText, quote_identifier, quote_qualified, sql,
};
use mergus_publish::{CheckEvent, CheckSession, CheckStatus, PinnedTable, pin_sources, run_checks};
use serde_json::Value;

use super::kinds::{Kind, Relation, kinds};

/// The name the gold is attached as, which no source has.
const LAKE: &str = "lake";

/// A new directory for the test `test`.
fn directory(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(["checks-", test].concat());
    let _ = RealFileSystem.remove_dir_all(&dir);
    RealFileSystem.create_dir_all(&dir.join("data")).unwrap();
    dir
}

/// A connection with a new DuckLake catalog in `dir`, or `None` outside CI when the `ducklake`
/// extension cannot be downloaded.
fn lake(dir: &Path) -> Option<Box<dyn DatabaseConnection>> {
    let cache = RealEnvironment.cache_dir()?;
    let mut connection = RealDatabase::new(&cache)
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    let catalog = DuckLakeCatalog {
        alias: LAKE.to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    match connection.attach_ducklake(&catalog, &mergus_ports::DuckLakeAccess::default()) {
        Ok(()) => Some(connection),
        Err(error @ PortError::ExtensionUnavailable { .. }) => {
            assert!(RealEnvironment.var("CI").is_none(), "{error}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// Writes `rows` in the table `name` of the lake, whose columns are those of `relation`.
fn write(connection: &mut dyn DatabaseConnection, name: &str, relation: &Relation, rows: &str) {
    let columns = relation.columns.iter().map(|(column, storage)| {
        sql!(
            "{column} {storage}",
            column = quote_identifier(column),
            storage = SqlText::column_type(storage).unwrap()
        )
    });
    let table = quote_qualified(&[LAKE, name]);
    let columns = SqlText::join(columns, &sql!(", "));
    let create = sql!(
        "CREATE OR REPLACE TABLE {table} ({columns})",
        table,
        columns
    );
    connection.execute(&create, &[]).unwrap();
    let rows = SqlText::external(rows);
    let insert = sql!("INSERT INTO {table} VALUES {rows}", table, rows);
    connection.execute(&insert, &[]).unwrap();
}

/// The latest version of the lake.
fn version(connection: &mut dyn DatabaseConnection) -> VersionRef {
    let latest = sql!("SELECT max(snapshot_id)::VARCHAR FROM lake.snapshots()");
    let batches = connection.query_arrow(&latest, &[]).unwrap();
    let ids = arrow::array::AsArray::as_string::<i32>(batches[0].column(0));
    VersionRef::new(ids.value(0))
}

/// How each check of `document` that is not of a summary ended on `connection`, by its `kind`.
fn results(connection: &mut dyn DatabaseConnection, document: &Value) -> Vec<(String, i64)> {
    let checks = IntegrityChecks {
        model_hash: String::new(),
        schema_document_id: String::new(),
        document: document.clone(),
    };
    let (clock, cancel) = (RealClock::new(), CancelToken::new());
    let mut session = CheckSession {
        connection,
        clock: &clock,
        cancel: &cancel,
    };
    let mut results = Vec::new();
    run_checks(&mut session, &checks.checks().unwrap(), &mut |event| {
        let result = match event {
            CheckEvent::Result(result) => result,
            CheckEvent::Omitted(omitted) => panic!("{}", omitted.message()),
        };
        let passed = result.failing_rows == 0;
        assert_eq!(result.status == CheckStatus::Passed, passed);
        let kind = result.check_id.split(':').next().unwrap();
        results.push((kind.to_owned(), result.failing_rows));
    })
    .unwrap();
    results
}

/// Runs the checks of `document` on the tables of `kind`: on the rows that break one, pinned
/// before a later commit, then on the right ones. `test` names its directories.
fn runs(test: &str, kind: &Kind, document: &Value) {
    let Some(mut connection) = lake(&directory(&[test, kind.fixture].concat())) else {
        return;
    };
    let connection = connection.as_mut();
    let tables = || (0..).map(|index: usize| ["t", &index.to_string()].concat());
    let write_all = |connection: &mut dyn DatabaseConnection, wrong: bool| {
        for (relation, table) in kind.relations.iter().zip(tables()) {
            let rows = if wrong {
                relation.wrong
            } else {
                relation.right
            };
            write(connection, &table, relation, rows);
        }
        version(connection)
    };
    let versions = [true, false].map(|wrong| write_all(connection, wrong));
    for (version, violations) in versions.iter().zip([kind.violations, 0]) {
        let pinned = kind.relations.iter().zip(tables());
        let pinned = pinned.map(|(relation, table)| PinnedTable {
            name: relation.source.to_owned(),
            table,
            version: version.clone(),
            staged: None,
        });
        pin_sources(connection, LAKE, &pinned.collect::<Vec<_>>()).unwrap();
        let results = results(connection, document);
        let failed: Vec<_> = results.iter().filter(|(_, rows)| *rows > 0).collect();
        let expected = (kind.check.to_owned(), violations);
        assert!(results.contains(&expected), "{}: {results:?}", kind.fixture);
        assert_eq!(failed.len(), usize::from(violations > 0), "{results:?}");
    }
}

/// The document that the Menura on `PATH` prints for `kind`.
fn printed(kind: &Kind) -> Value {
    let relations = kind.relations.iter().map(|relation| SchemaRelation {
        source: relation.source.to_owned(),
        columns: relation
            .columns
            .iter()
            .map(|(name, storage)| SchemaColumn {
                name: (*name).to_owned(),
                storage_type: (*storage).to_owned(),
            })
            .collect(),
        not_null: [].into(),
    });
    let mut relations: Vec<SchemaRelation> = relations.collect();
    relations.sort_by(|a, b| a.source.cmp(&b.source));
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let id = document_id("ducklake", "prod", "1").unwrap();
    let schema = catalog_schema(&id, &engine, &relations).document;
    let dir = directory(&["menura-", kind.fixture].concat());
    let (model, catalog) = (dir.join("model.yaml"), dir.join("schema.json"));
    for (path, document) in [(&model, &kind.model), (&catalog, &schema)] {
        let text = document.to_string();
        RealFileSystem.write(path, text.as_bytes()).unwrap();
    }
    let inputs = IntegrityInputs {
        model: &model,
        catalog_schema: &catalog,
        model_hash: "",
        schema_document_id: "",
    };
    let menura = Menura::new(&RealProcess, &RealEnvironment);
    menura.integrity_checks(None, &inputs).unwrap().document
}

#[test]
fn mg_req_0234_3_each_check_that_menura_writes_reads_its_tables() {
    for kind in kinds() {
        runs("printed-", &kind, &printed(&kind));
    }
}

#[test]
fn mg_req_0234_3_each_check_that_menura_wrote_reads_its_tables() {
    for kind in kinds() {
        runs(
            "fixture-",
            &kind,
            &serde_json::from_str(kind.document).unwrap(),
        );
    }
}
