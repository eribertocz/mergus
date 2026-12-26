//! The contract test of MG-REQ-0217.2: the Menura program on `PATH`, the pin or the next
//! release of the CI matrix, accepts the `catalog_schema` Mergus emits, and Mergus accepts the
//! documents it prints (MG-REQ-0299.5). CI installs the program (MG-REQ-0299.3).

#[cfg(test)]
mod checks;
#[cfg(test)]
mod kinds;

use std::path::{Path, PathBuf};

use mergus_catalog::{
    EngineVersion, SchemaColumn, SchemaRelation, catalog_schema, check_document, document_id,
};
use mergus_menura::{IntegrityInputs, Menura};
use mergus_plan::GateCheck;
use mergus_ports::FileSystem;
use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess};
use mergus_publish::{PublishedSchema, SchemaChange, schema_gate};
use serde_json::Value;

/// The Ossie models of the test, each one dataset over the gold relation `orders`: one with no
/// deprecated form, and one with a form whose warning has the member `removal`, new in Menura
/// 1.7.0 (MG-REQ-0222).
fn models() -> [PathBuf; 2] {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/menura");
    ["model.yaml", "deprecated.yaml"].map(|name| folder.join(name))
}

fn column(name: &str, storage_type: &str) -> SchemaColumn {
    SchemaColumn {
        name: name.to_owned(),
        storage_type: storage_type.to_owned(),
    }
}

/// The `catalog_schema` Mergus emits for `orders`.
#[cfg(test)]
fn emitted() -> Value {
    let id = document_id("ducklake", "prod", "1").unwrap();
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let orders = SchemaRelation {
        source: "orders".to_owned(),
        columns: vec![
            column("id", "BIGINT"),
            column("ordered_on", "DATE"),
            column("amount", "DECIMAL(18,2)"),
        ],
        not_null: ["id".to_owned()].into(),
    };
    catalog_schema(&id, &engine, &[orders]).document
}

#[test]
fn mg_req_0217_menura_accepts_emitted_documents() {
    let schema = emitted();
    check_document(&schema).unwrap();
    let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-menura");
    let candidate = dir.join("catalog_schema.json");
    RealFileSystem
        .write(&candidate, schema.to_string().as_bytes())
        .unwrap();

    let menura = Menura::new(&RealProcess, &RealEnvironment);
    for (model, deprecated) in models().into_iter().zip([false, true]) {
        menura.probe_version(&model).unwrap();
        let report = menura.validate(&model, &candidate).unwrap();
        let warned = report.warnings.iter().any(|it| it.code == "W0C-02");
        assert_eq!(warned, deprecated, "{report:?}");
        // A new `W0*` warning blocks (MG-REQ-0232), and one the published schema has does not.
        let published = if deprecated {
            PublishedSchema::Different(&candidate)
        } else {
            PublishedSchema::None
        };
        let change = SchemaChange {
            model: &model,
            candidate: &candidate,
            candidate_document: &schema,
            published,
        };
        let check = schema_gate(&menura, &change).unwrap();
        assert_eq!(check, GateCheck::Checked(Vec::new()));
        let inputs = IntegrityInputs {
            model: &model,
            catalog_schema: &candidate,
            model_hash: "",
            schema_document_id: "",
        };
        menura.integrity_checks(None, &inputs).unwrap();
    }
}
