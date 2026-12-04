//! MG-REQ-0103: a project with raw, intermediate and gold models publishes only its gold
//! models, as `gold.<schema>.<table>`, in the `catalog_schema` given to Menura.
//!
//! No production step yet selects the gold models of a project for stage 6 (#435): the
//! test builds the relations from the published names of the project layout.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_catalog::{
    DocumentId, EngineVersion, SchemaColumn, SchemaRelation, catalog_schema, check_document,
};
use mergus_ports::FileSystem;
use mergus_project::read_layout;
use mergus_sim::SimFileSystem;

/// The files of a project: a source (raw), intermediate models and gold models.
const FILES: [(&str, &str); 6] = [
    ("sources/shop.toml", "[source]\n"),
    ("models/stg_orders.sql", "SELECT 1 AS id"),
    ("models/staging/stg_customers.sql", "SELECT 1 AS id"),
    ("models/marts/gold/not_gold.sql", "SELECT 1 AS id"),
    ("models/gold/sales/orders.sql", "SELECT 1 AS id"),
    ("models/gold/finance/revenue.sql", "SELECT 1 AS id"),
];

#[cfg(test)]
fn project() -> SimFileSystem {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    for (path, contents) in FILES {
        let path = root.join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, contents.as_bytes()).unwrap();
    }
    files
}

#[test]
fn mg_req_0103_only_gold_in_catalog() {
    let files = project();
    let layout = read_layout(&files, Path::new("/project")).unwrap();
    assert_eq!(layout.models.len(), 5, "{layout:?}");
    let relations: Vec<SchemaRelation> = layout
        .models
        .iter()
        .filter_map(|model| model.published_name())
        .map(|source| SchemaRelation {
            source,
            columns: vec![SchemaColumn {
                name: "id".to_owned(),
                storage_type: "INTEGER".to_owned(),
            }],
            not_null: BTreeSet::new(),
        })
        .collect();
    let id = DocumentId {
        origin: "ducklake:prod".to_owned(),
        snapshot: "1".to_owned(),
    };
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let document = catalog_schema(&id, &engine, &relations).document;
    check_document(&document).unwrap();
    let sources: BTreeSet<&str> = document["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|relation| relation["source"].as_str().unwrap())
        .collect();
    let expected = BTreeSet::from(["gold.finance.revenue", "gold.sales.orders"]);
    assert_eq!(sources, expected);
}
