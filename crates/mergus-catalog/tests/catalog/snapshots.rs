//! MG-REQ-0105: the manifest and the documents of the catalog, whole, are compared with
//! snapshots. A change of one is accepted by reviewing the change of its `.snap` file.

#[cfg(test)]
use crate::common;

use std::collections::{BTreeMap, BTreeSet};

use common::{manifest, manifest_id, table};
use mergus_catalog::{
    EngineVersion, Grain, Partitioning, PeriodVersion, SchemaColumn, SchemaRelation,
    catalog_schema, catalog_state, document_id, seal,
};
use mergus_contracts::generated::mergus_manifest_v1::Table;
use serde_json::Value;

#[cfg(test)]
fn shown(document: &Value) -> String {
    serde_json::to_string_pretty(document).unwrap()
}

#[test]
fn mg_req_0105_manifest_snapshot() {
    let first = seal(manifest(&manifest_id('a'), None), None).unwrap();
    let second = manifest(&manifest_id('b'), Some(&manifest_id('a')));
    let second = seal(second, Some(first.hash())).unwrap();
    let written: Value = serde_json::from_slice(second.bytes()).unwrap();
    insta::assert_snapshot!("manifest", shown(&written));
}

#[test]
fn mg_req_0105_catalog_snapshots() {
    let schema_id = document_id("ducklake", "prod", "8").unwrap();
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let column = |name: &str, storage_type: &str| SchemaColumn {
        name: name.to_owned(),
        storage_type: storage_type.to_owned(),
    };
    let relation = SchemaRelation {
        source: "orders".to_owned(),
        columns: vec![
            column("order_id", "BIGINT"),
            column("amount", "DECIMAL(18,2)"),
            column("sold_at", "TIMESTAMPTZ"),
            column("tags", "VARCHAR[]"),
            column("place", "GEOMETRY"),
        ],
        not_null: BTreeSet::from(["order_id".to_owned()]),
    };
    let schema = catalog_schema(&schema_id, &engine, &[relation]);
    insta::assert_snapshot!("catalog_schema", shown(&schema.document));

    let state_id = document_id("ducklake", "prod", "9").unwrap();
    let sales = Table {
        name: "sales".to_owned(),
        physical: "gold.sales".to_owned(),
        data_token: Some("p2".to_owned()),
        ..table()
    };
    let version = |period: &str, token: &str| PeriodVersion {
        period: period.to_owned(),
        token: token.to_owned(),
    };
    let by_month = Partitioning {
        column: "sold_at".to_owned(),
        grain: Grain::Month,
        versions: vec![version("2026-01", "p1"), version("2026-02", "p2")],
    };
    let partitions = BTreeMap::from([("sales".to_owned(), by_month)]);
    let state = catalog_state(&state_id, &schema_id, &[table(), sales], &partitions).unwrap();
    insta::assert_snapshot!("catalog_state", shown(&state));
}
