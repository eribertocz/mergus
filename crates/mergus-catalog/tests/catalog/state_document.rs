//! The `catalog_state` document: period tokens, relation versions and live relations.

#[cfg(test)]
use crate::common;

use std::collections::BTreeMap;

use mergus_catalog::{
    DocumentError, Grain, Partitioning, PeriodRows, PeriodVersion, catalog_state, check_data_token,
    check_live_relations, document_id, period_tokens,
};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table, TableLevel};
use mergus_contracts::names::{MENURA_CATALOG_STATE, MENURA_CATALOG_STATE_VERSION};
use serde_json::json;

fn version(period: &str, token: &str) -> PeriodVersion {
    PeriodVersion {
        period: period.to_owned(),
        token: token.to_owned(),
    }
}

fn rows(period: &str, rows: u64, changed: bool) -> PeriodRows<'_> {
    PeriodRows {
        period,
        rows,
        changed,
    }
}

/// A changed period, even a partial correction, gets a new token; an unchanged period keeps
/// its token; a period left without rows leaves the list.
#[test]
fn mg_req_0213_period_tokens_track_row_changes() {
    let previous = [
        version("2026-01", "a"),
        version("2026-02", "a"),
        version("2026-03", "b"),
    ];
    let current = [
        rows("2026-01", 10, false),
        rows("2026-02", 12, true),
        rows("2026-03", 0, true),
        rows("2026-04", 5, true),
    ];
    let tokens = period_tokens(&previous, &current, "c").unwrap();
    assert_eq!(
        tokens,
        [
            version("2026-01", "a"),
            version("2026-02", "c"),
            version("2026-04", "c"),
        ]
    );

    // A changed period never keeps its token.
    assert_eq!(
        period_tokens(&previous, &[rows("2026-03", 1, true)], "b"),
        Err(DocumentError::TokenReused {
            period: "2026-03".to_owned()
        })
    );
    // A period with rows that has no token yet must be a change.
    assert_eq!(
        period_tokens(&previous, &[rows("2026-09", 1, false)], "c"),
        Err(DocumentError::UnversionedPeriod {
            period: "2026-09".to_owned()
        })
    );
}

fn table(name: &str, level: TableLevel, token: Option<&str>) -> Table {
    Table {
        name: name.to_owned(),
        physical: format!("gold.{name}"),
        level,
        data_version: None,
        data_token: token.map(str::to_owned),
        row_count: token.map(|_| 10),
        live: level == TableLevel::F,
        ..common::table()
    }
}

/// An unpartitioned relation carries `version` with the table's `data_token`; a partitioned one
/// carries `partitions` with the period tokens, and its `data_token` changes exactly when a
/// period token changes.
#[test]
fn mg_req_0218_relation_versions_are_data_tokens() {
    let id = document_id("ducklake", "prod", "9").unwrap();
    let schema_id = document_id("ducklake", "prod", "8").unwrap();
    let tables = [
        table("orders", TableLevel::A, Some("5")),
        table("sales", TableLevel::C, Some("p2")),
    ];
    let partitioned = BTreeMap::from([(
        "sales".to_owned(),
        Partitioning {
            column: "sold_at".to_owned(),
            grain: Grain::Month,
            versions: vec![version("2026-01", "p1"), version("2026-02", "p2")],
        },
    )]);
    let state = catalog_state(&id, &schema_id, &tables, &partitioned).unwrap();
    assert_eq!(state["contract"], MENURA_CATALOG_STATE);
    assert_eq!(state["contract_version"], MENURA_CATALOG_STATE_VERSION);
    assert_eq!(
        state["schema_document_id"],
        json!({"origin": "ducklake:prod", "snapshot": "8"})
    );
    assert_eq!(
        state["relations"][0],
        json!({
            "source": "orders",
            "row_count_estimate": 10,
            "version": {"origin": "ducklake:prod", "snapshot": "5"},
        })
    );
    assert_eq!(
        state["relations"][1],
        json!({
            "source": "sales",
            "row_count_estimate": 10,
            "partitions": {
                "column": "sold_at",
                "grain": "month",
                "versions": [
                    {"period": "2026-01", "version": {"origin": "ducklake:prod", "snapshot": "p1"}},
                    {"period": "2026-02", "version": {"origin": "ducklake:prod", "snapshot": "p2"}},
                ],
            },
        })
    );

    unversioned_table_fails();
    data_token_follows_period_tokens();
}

/// A table that is not live and has no `data_token` cannot be versioned.
#[cfg(test)]
fn unversioned_table_fails() {
    let id = document_id("ducklake", "prod", "9").unwrap();
    let schema_id = document_id("ducklake", "prod", "8").unwrap();
    let unversioned = [table("orders", TableLevel::A, None)];
    assert_eq!(
        catalog_state(&id, &schema_id, &unversioned, &BTreeMap::new()),
        Err(DocumentError::MissingToken {
            relation: "orders".to_owned()
        })
    );
}

/// The `data_token` of a partitioned table changes exactly when a period token changes
/// (MG-REQ-0218.2).
#[cfg(test)]
fn data_token_follows_period_tokens() {
    let before = [version("2026-01", "p1")];
    let changed = [version("2026-01", "p2")];
    assert!(check_data_token("sales", Some(("t1", &before)), "t1", &before).is_ok());
    assert!(check_data_token("sales", Some(("t1", &before)), "t2", &changed).is_ok());
    assert!(check_data_token("sales", None, "t1", &before).is_ok());
    for (token, versions) in [("t2", &before), ("t1", &changed)] {
        assert_eq!(
            check_data_token("sales", Some(("t1", &before)), token, versions),
            Err(DocumentError::DataTokenMismatch {
                relation: "sales".to_owned()
            })
        );
    }
    // A period that leaves the list is a change too.
    assert!(check_data_token("sales", Some(("t1", &before)), "t2", &[]).is_ok());
}

/// Live relations are omitted from the state; the check against the manifest fails with
/// `MG-0208`, naming the relation, when a live relation is listed or another one is missing.
#[test]
fn mg_req_0219_live_relations_omitted_and_others_listed() {
    let id = document_id("ducklake", "prod", "9").unwrap();
    let schema_id = document_id("ducklake", "prod", "8").unwrap();
    let mut manifest = common::manifest(&common::manifest_id('1'), None);
    manifest.tables = vec![
        table("orders", TableLevel::A, Some("5")),
        table("events", TableLevel::F, None),
    ];
    let state = catalog_state(&id, &schema_id, &manifest.tables, &BTreeMap::new()).unwrap();
    assert_eq!(state["relations"].as_array().unwrap().len(), 1);
    assert_eq!(state["relations"][0]["source"], "orders");

    let schema = json!({"relations": [{"source": "orders"}, {"source": "events"}]});
    assert!(check_live_relations(&schema, &state, &manifest).is_ok());

    // A live relation listed in the state.
    let listed = json!({"relations": [{"source": "orders"}, {"source": "events"}]});
    let error = check_live_relations(&schema, &listed, &manifest).unwrap_err();
    assert_eq!(
        error,
        DocumentError::LiveMismatch {
            relation: "events".to_owned(),
            live: true
        }
    );
    assert_eq!(error.code(), Some("MG-0208"));
    assert!(error.to_string().contains("`events`"));
    missing_or_unknown_relations_fail(&schema, &manifest);
}

/// A relation that is not live and missing from the state, or that names no manifest table,
/// fails with `MG-0208`.
#[cfg(test)]
fn missing_or_unknown_relations_fail(schema: &serde_json::Value, manifest: &MergusManifest) {
    // A relation that is not live, missing from the state.
    let missing = json!({"relations": []});
    let error = check_live_relations(schema, &missing, manifest).unwrap_err();
    assert_eq!(
        error,
        DocumentError::LiveMismatch {
            relation: "orders".to_owned(),
            live: false
        }
    );
    assert_eq!(error.code(), Some("MG-0208"));
    assert!(error.to_string().contains("`orders`"));

    // A relation whose `source` is no manifest table `name`, even listed (MG-REQ-0219.1).
    let physical = json!({"relations": [{"source": "gold.orders"}]});
    let error = check_live_relations(&physical, &physical, manifest).unwrap_err();
    assert_eq!(
        error,
        DocumentError::UnknownRelation {
            relation: "gold.orders".to_owned()
        }
    );
    assert_eq!(error.code(), Some("MG-0208"));
}
