//! What a run says is what it did (#896), the real binary on real DuckDB files: the catalog
//! documents, the tests outside gold and the lineage. The
//! tests skip when the DuckDB extensions are not cached and cannot be downloaded, or when
//! Menura is not on `PATH`, and `CI` is unset; in CI they fail instead.

mod dev_gold;
mod documents;
mod lineage;
mod results;
mod same_sql;
mod sequences;
mod starts;
mod tested;
mod unproved;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, SqlText};
use mergus_sim::WrittenModel;
use serde_json::Value;

use crate::support::{declare, mergus, new_project, operations_of, published_in, write};

/// The Ossie model of the table `gold.sales.a`, whose key is `id`.
const OSSIE: &str = r#"version: "0.1.1"
semantic_model:
  - name: shop
    description: The tables of the shop.
    custom_extensions:
      - vendor_name: COMMON
        data: '{"namespace": "menura", "version": 1, "security_context": {"roles": ["analyst"], "attributes": []}}'
    datasets:
      - name: a
        source: gold.sales.a
        primary_key: [id]
        fields:
          - name: id
            expression: {dialects: [{dialect: ANSI_SQL, expression: id}]}
        custom_extensions:
          - vendor_name: COMMON
            data: '{"namespace": "menura", "version": 1, "access": {"mode": "roles", "roles": ["analyst"]}}'
"#;

/// The column `id`, which may be empty, and the same one, which may not.
const ID: [&str; 1] = ["id: int32"];
const NEEDED: [&str; 1] = ["id: {type: int32, required: true}"];

/// A new project for the test `name` with a gold and the tables `models`.
#[cfg(test)]
fn gold_project(name: &str, models: &[WrittenModel]) -> PathBuf {
    let root = new_project(name);
    write(&root.join("code/ossie").join("shop.yaml"), OSSIE);
    write(&root.join("code/ossie").join("latest"), "shop.yaml\n");
    declare(&root, models);
    root
}

/// The SQL file of the table `name`, the last part of the name of its model, of `root`.
#[cfg(test)]
fn code_of(root: &Path, name: &str) -> PathBuf {
    root.join("code/models").join(format!("{name}.sql"))
}

/// Deletes the model of the table `name` of `root`: its declaration and its SQL.
#[cfg(test)]
fn delete(root: &Path, name: &str) {
    let declaration = code_of(root, name).with_extension("model.yaml");
    for file in [declaration, code_of(root, name)] {
        RealFileSystem.remove_file(&file).unwrap();
    }
}

/// The diagnostics of `events` with their severity, by code.
#[cfg(test)]
fn diagnosed<'e>(events: &'e [Value], severity: &str) -> Vec<(&'e str, &'e str)> {
    let found = events
        .iter()
        .filter(|it| it["type"] == "diagnostic" && it["severity"] == severity);
    found
        .map(|it| {
            (
                it["code"].as_str().unwrap(),
                it["message"].as_str().unwrap(),
            )
        })
        .collect()
}

/// The events of the command `args`, which must end with exit code 0.
#[cfg(test)]
fn passes(root: &Path, args: &[&str]) -> Vec<Value> {
    let (events, code, stderr) = mergus(root, args);
    assert_eq!(code, Some(0), "{args:?}\n{events:#?}\n{stderr}");
    events
}

/// The current `prod` manifest of `root`.
#[cfg(test)]
fn manifest(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
}

/// The `catalog_schema` that `manifest` names.
#[cfg(test)]
fn schema_of(root: &Path, manifest: &MergusManifest) -> Value {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id: &DocumentId = &manifest.schema_document_id;
    serde_json::from_slice(&catalog.read_document(DocumentKind::Schema, id).unwrap()).unwrap()
}

/// Whether each column of each relation of the current `catalog_schema` may be null, by
/// `<relation>.<column>`.
#[cfg(test)]
fn nullable(root: &Path) -> BTreeMap<String, bool> {
    let schema = schema_of(root, &manifest(root));
    let mut found = BTreeMap::new();
    for relation in schema["relations"].as_array().unwrap() {
        let source = relation["source"].as_str().unwrap();
        for column in relation["columns"].as_array().unwrap() {
            let name = format!("{source}.{}", column["name"].as_str().unwrap());
            found.insert(name, column["nullable"].as_bool().unwrap());
        }
    }
    found
}

/// The catalog documents stored in `root`, their bytes by path.
#[cfg(test)]
fn documents(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let catalog = published_in(root).join("catalog").join("ducklake%3Aprod");
    for kind in ["schema", "state"] {
        for path in RealFileSystem.list_dir(&catalog.join(kind)).unwrap() {
            let bytes = RealFileSystem.read(&path).unwrap();
            found.insert(path, bytes);
        }
    }
    found
}

/// The one number `query` gives in the operations of `root`.
#[cfg(test)]
fn counted(root: &Path, query: &SqlText) -> usize {
    let batches = operations_of(root).query_arrow(query, &[]).unwrap();
    let found = batches[0].column(0).as_primitive::<Int64Type>().value(0);
    usize::try_from(found).unwrap()
}
