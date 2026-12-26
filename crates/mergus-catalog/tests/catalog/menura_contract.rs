//! MG-REQ-0210, MG-REQ-0217: the catalog documents Mergus emits match the JSON Schemas of the
//! pinned Menura release and carry only `menura.*` contract names.

#![cfg(test)]

use crate::common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_catalog::{
    CheckState, DocumentError, EngineVersion, Grain, Partitioning, PeriodVersion, SchemaColumn,
    SchemaRelation, add_checks, catalog_schema, catalog_state, check_document, document_id,
};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_contracts::names::{
    MENURA_CATALOG_SCHEMA, MENURA_CATALOG_SCHEMA_VERSION, MENURA_CATALOG_STATE,
    MENURA_CATALOG_STATE_VERSION, MENURA_INTEGRITY_CHECKS, MENURA_MIGRATION_REPORT,
    MENURA_VALIDATION_REPORT,
};
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::{Value, json};

const HASH: &str = "8b5f1c0e2a3d4f6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn column(name: &str, storage_type: &str) -> SchemaColumn {
    SchemaColumn {
        name: name.to_owned(),
        storage_type: storage_type.to_owned(),
    }
}

/// A schema with every kind of logical type, an unsupported one included.
fn schema() -> Value {
    let id = document_id("ducklake", "prod", "8").unwrap();
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let orders = SchemaRelation {
        source: "orders".to_owned(),
        columns: vec![
            column("id", "BIGINT"),
            column("amount", "DECIMAL(18,2)"),
            column("ordered_at", "TIMESTAMP WITH TIME ZONE"),
            column("tags", "VARCHAR[]"),
            column("paid", "BOOLEAN"),
            column("ratio", "DOUBLE"),
            column("day", "DATE"),
            column("shape", "GEOMETRY"),
        ],
        not_null: ["id".to_owned()].into(),
    };
    let sales = SchemaRelation {
        source: "sales".to_owned(),
        columns: vec![column("sold_at", "DATE"), column("total", "HUGEINT")],
        not_null: Default::default(),
    };
    catalog_schema(&id, &engine, &[orders, sales]).document
}

fn table(name: &str, token: &str) -> Table {
    Table {
        name: name.to_owned(),
        physical: format!("gold.{name}"),
        level: TableLevel::A,
        data_token: Some(token.to_owned()),
        row_count: Some(10),
        ..common::table()
    }
}

/// A state with an unpartitioned relation, a partitioned one and two checks.
fn state() -> Value {
    let id = document_id("ducklake", "prod", "9").unwrap();
    let schema_id = document_id("ducklake", "prod", "8").unwrap();
    let tables = [table("orders", "9"), table("sales", "9")];
    let partitioned = BTreeMap::from([(
        "sales".to_owned(),
        Partitioning {
            column: "sold_at".to_owned(),
            grain: Grain::Month,
            versions: vec![PeriodVersion {
                period: "2026-01".to_owned(),
                token: "9".to_owned(),
            }],
        },
    )]);
    let mut state = catalog_state(&id, &schema_id, &tables, &partitioned).unwrap();
    let sources = ["orders".to_owned(), "sales".to_owned()];
    let checks = [
        CheckState {
            target: "orders",
            check: "key_uniqueness",
            definition_hash: HASH,
            passed: true,
            sources: &sources[..1],
        },
        CheckState {
            target: "sales",
            check: "orphan_keys",
            definition_hash: HASH,
            passed: false,
            sources: &sources,
        },
    ];
    add_checks(&mut state, &id, &tables, &checks).unwrap();
    state
}

/// MG-REQ-0210.1: both documents match the vendored schemas, chosen by `contract` and
/// `contract_version`, never by `$id`; a document that does not match is refused.
#[test]
fn mg_req_0210_catalog_valid_against_pinned_menura() {
    let (schema, state) = (schema(), state());
    check_document(&schema).unwrap();
    check_document(&state).unwrap();
    // Menura 1.7.0 gives `catalog_schema` contract version 1.1.0 and `catalog_state` 1.2.0
    // (its CAT-2.1).
    assert_eq!(schema["contract_version"], MENURA_CATALOG_SCHEMA_VERSION);
    assert_eq!(state["contract_version"], MENURA_CATALOG_STATE_VERSION);
    assert_eq!(MENURA_CATALOG_SCHEMA_VERSION, "1.1.0");

    // The schema is chosen by `contract` and `contract_version`: a `$id` plays no part, and a
    // version the pinned release does not hold is refused.
    let mut with_id = state.clone();
    with_id["$id"] = json!("https://example.invalid/catalog-schema");
    assert!(matches!(
        check_document(&with_id),
        Err(DocumentError::SchemaViolation { .. })
    ));
    let mut other = schema.clone();
    other["contract_version"] = json!("9.0.0");
    assert_eq!(
        check_document(&other),
        Err(DocumentError::UnknownContract {
            contract: MENURA_CATALOG_SCHEMA.to_owned(),
            version: "9.0.0".to_owned(),
        })
    );
    let mut swapped = schema.clone();
    swapped["contract"] = json!(MENURA_CATALOG_STATE);
    swapped["contract_version"] = json!(MENURA_CATALOG_STATE_VERSION);
    assert!(matches!(
        check_document(&swapped),
        Err(DocumentError::SchemaViolation { .. })
    ));

    // A relation with both a version and partitions, and a check of kind `summary`.
    let mut both = state.clone();
    both["relations"][1]["version"] = json!({"origin": "ducklake:prod", "snapshot": "9"});
    let mut summary = state.clone();
    summary["checks"][0]["check"] = json!("summary");
    for refused in [both, summary] {
        match check_document(&refused) {
            Err(DocumentError::SchemaViolation { contract, .. }) => {
                assert_eq!(contract, MENURA_CATALOG_STATE);
            }
            other => panic!("expected a schema violation, got {other:?}"),
        }
    }
}

/// MG-REQ-0217.1: the five Menura names are constants spelled `menura.*`; the documents carry
/// them; no string literal of the code holds a former name, which starts `semantic_compiler`.
#[test]
fn mg_req_0217_contract_names_from_constants() {
    assert_eq!(MENURA_CATALOG_SCHEMA, "menura.catalog_schema");
    assert_eq!(MENURA_CATALOG_STATE, "menura.catalog_state");
    assert_eq!(MENURA_INTEGRITY_CHECKS, "menura.integrity_checks");
    assert_eq!(MENURA_VALIDATION_REPORT, "menura.validation_report");
    assert_eq!(MENURA_MIGRATION_REPORT, "menura.migration_report");
    assert_eq!(schema()["contract"], MENURA_CATALOG_SCHEMA);
    assert_eq!(state()["contract"], MENURA_CATALOG_STATE);

    let fs = RealFileSystem;
    let mut pending = vec![root().join("crates")];
    let mut sources = 0;
    while let Some(path) = pending.pop() {
        if path.extension().is_none() {
            pending.extend(fs.list_dir(&path).unwrap_or_default());
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = String::from_utf8(fs.read(&path).unwrap()).unwrap();
            assert!(
                !text.contains(concat!("\"semantic", "_compiler")),
                "{} names a former contract",
                path.display()
            );
            sources += 1;
        }
    }
    assert!(sources > 100);
}

/// MG-REQ-0217.2, .3: the next Menura release is written once in CI, empty while the pin is
/// the newest 1.x release, so the contract tests run against the pin alone.
#[test]
fn mg_req_0217_ci_matrix_of_menura_releases() {
    let ci = RealFileSystem
        .read(&root().join(".github/workflows/ci.yml"))
        .unwrap();
    let ci = String::from_utf8(ci).unwrap();
    let definitions: Vec<&str> = ci
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("MENURA_NEXT_VERSION:"))
        .collect();
    assert_eq!(definitions, [r#"MENURA_NEXT_VERSION: """#]);
    // MG-REQ-0136.9: the action `.github/actions/menura` installs the release it is given
    // from its archive when Mergus holds its SHA-256 (MG-REQ-0221.3), or else from its tag, and the next release is given to it as the pin is.
    let action = RealFileSystem
        .read(&root().join(".github/actions/menura/action.yml"))
        .unwrap();
    let action = String::from_utf8(action).unwrap();
    assert!(ci.contains(
        "version: ${{ matrix.menura == 'next' && env.MENURA_NEXT_VERSION || env.MENURA_VERSION }}"
    ));
    assert!(action.contains(r#"--tag "v$VERSION" menura-cli"#));
    assert!(!ci.contains("releases/download"));
    let download = action.find("releases/download").unwrap();
    assert!(download < action.find(r#"if [ "$found" != "$sha256" ]"#).unwrap());
}
