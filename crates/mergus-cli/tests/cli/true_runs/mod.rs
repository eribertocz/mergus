//! What a run says is what it did (#896), the real binary on real DuckDB files: the catalog
//! documents, the periods, the run parameters, the tests outside gold and the lineage. The
//! tests skip when the DuckDB extensions are not cached and cannot be downloaded, or when
//! Menura is not on `PATH`, and `CI` is unset; in CI they fail instead.

mod dev_gold;
mod documents;
mod lineage;
mod parameters;
mod periods;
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
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, FileSystem, SqlText};
use serde_json::Value;

use crate::support::{mergus, new_project, write};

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

/// A new project for the test `name` with a gold and the files `models`, each under `models/`.
#[cfg(test)]
fn gold_project(name: &str, models: &[(&str, &str)]) -> PathBuf {
    let root = new_project(name);
    let toml = root.join("project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n");
    write(&toml, &text);
    write(&root.join("ossie").join("shop.yaml"), OSSIE);
    write(&root.join("ossie").join("latest"), "shop.yaml\n");
    for (path, text) in models {
        write(&model(&root, path), text);
    }
    root
}

/// The file `path` under `models/` of `root`.
#[cfg(test)]
fn model(root: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(root.join("models"), |path, part| path.join(part))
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
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
}

/// The `catalog_schema` that `manifest` names.
#[cfg(test)]
fn schema_of(root: &Path, manifest: &MergusManifest) -> Value {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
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
    let catalog = root.join("gold").join("catalog").join("ducklake%3Aprod");
    for kind in ["schema", "state"] {
        for path in RealFileSystem.list_dir(&catalog.join(kind)).unwrap() {
            let bytes = RealFileSystem.read(&path).unwrap();
            found.insert(path, bytes);
        }
    }
    found
}

/// The one number `query` gives in the operational state of `root`.
#[cfg(test)]
fn counted(root: &Path, query: &SqlText) -> usize {
    let path = root.join("lake").join("ops").join("ops.duckdb");
    let database = RealDatabase::new(&root.join("cache"));
    let mut connection = database.connect(&DatabaseLocation::File(path)).unwrap();
    let batches = connection.query_arrow(query, &[]).unwrap();
    let found = batches[0].column(0).as_primitive::<Int64Type>().value(0);
    usize::try_from(found).unwrap()
}
