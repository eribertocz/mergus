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
use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{FileSystem, Random};
use mergus_runtime::{PublishedSchema, SchemaChange, schema_gate};

/// The Ossie model of the test: one dataset over the gold relation `orders`.
fn model() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/menura/model.yaml")
}

fn column(name: &str, storage_type: &str) -> SchemaColumn {
    SchemaColumn {
        name: name.to_owned(),
        storage_type: storage_type.to_owned(),
    }
}

#[test]
fn mg_req_0217_menura_accepts_emitted_documents() {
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
    let schema = catalog_schema(&id, &engine, &[orders]).document;
    check_document(&schema).unwrap();

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-menura-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    let candidate = dir.join("catalog_schema.json");
    RealFileSystem
        .write(&candidate, schema.to_string().as_bytes())
        .unwrap();

    let menura = Menura::new(&RealProcess, &RealEnvironment);
    let model = model();
    menura.probe_version(&model).unwrap();
    let change = SchemaChange {
        model: &model,
        candidate: &candidate,
        candidate_document: &schema,
        published: PublishedSchema::None,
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
    RealFileSystem.remove_dir_all(&dir).unwrap();
}
