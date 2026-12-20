//! MG-REQ-0237.8 and MG-REQ-0237.10: the relation of a built summary carries its
//! `aggregate_build`, which a later publication reads back to carry it over; a withdrawn
//! summary is missing from the state though it is not live.

#[cfg(test)]
use crate::common;

use std::collections::{BTreeMap, BTreeSet};

use mergus_catalog::{
    AggregateBuild, DocumentError, Grain, Partitioning, PeriodVersion, add_aggregate_builds,
    aggregate_build, aggregate_builds, build_definition, catalog_state, check_document,
    check_live_relations_withdrawn, check_state_rules, document_id, partition_versions,
};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use serde_json::json;

#[cfg(test)]
fn table(name: &str, token: &str) -> Table {
    Table {
        name: name.to_owned(),
        physical: name.to_owned(),
        level: TableLevel::A,
        data_version: None,
        data_token: Some(token.to_owned()),
        row_count: Some(4),
        live: false,
        ..common::table()
    }
}

#[cfg(test)]
fn version(period: &str, token: &str) -> PeriodVersion {
    PeriodVersion {
        period: period.to_owned(),
        token: token.to_owned(),
    }
}

/// The passed build of a summary over January and February 2026.
#[cfg(test)]
fn monthly(origin: &str, hash: &str, periods: &[PeriodVersion]) -> serde_json::Value {
    let build = AggregateBuild {
        definition_hash: hash,
        coverage_from: "2026-01",
        coverage_to: "2026-02",
        built_from: periods,
        passed: true,
    };
    aggregate_build(origin, &build)
}

#[test]
fn summary_relation_carries_its_aggregate_build() {
    let id = document_id("ducklake", "prod", "2").unwrap();
    let schema_id = document_id("ducklake", "prod", "2").unwrap();
    let tables = [table("orders", "1"), table("by_month", "2")];
    let periods = [version("2026-01-30", "1"), version("2026-02-02", "1")];
    let partitioned = BTreeMap::from([(
        "orders".to_owned(),
        Partitioning {
            column: "sold_on".to_owned(),
            grain: Grain::Day,
            versions: periods.to_vec(),
        },
    )]);
    let mut state = catalog_state(&id, &schema_id, &tables, &partitioned).unwrap();
    let hash = "2".repeat(64);
    let build = monthly(&id.origin, &hash, &periods);
    add_aggregate_builds(
        &mut state,
        &BTreeMap::from([("by_month".to_owned(), build)]),
    );

    // The state is valid for Menura: one of `version`, `partitions`, `aggregate_build`.
    check_document(&state).unwrap();
    let schema = json!({"relations": [{"source": "orders"}, {"source": "by_month"}]});
    check_state_rules(&state, &schema).unwrap();
    let summary = &state["relations"][1];
    assert!(summary.get("version").is_none());
    let built = &summary["aggregate_build"];
    assert_eq!(built["definition_hash"], hash);
    assert_eq!(built["integrity_check"]["definition_hash"], hash);
    assert_eq!(
        built["coverage"],
        json!({"from": "2026-01", "to": "2026-02"})
    );
    assert_eq!(built["built_from"], built["integrity_check"]["verified"]);
    assert_eq!(built["built_from"][0]["period"], "2026-01-30");
    assert_eq!(built["integrity_check"]["status"], "passed");
    assert_eq!(built["time_zone"], "UTC");

    // A later publication reads the build and the period tokens back.
    let builds = aggregate_builds(&state);
    assert_eq!(build_definition(&builds["by_month"]), Some(hash.as_str()));
    assert_eq!(partition_versions(&state)["orders"], periods);
}

#[test]
fn withdrawn_summary_is_missing_from_the_state() {
    let id = document_id("ducklake", "prod", "2").unwrap();
    let mut manifest = common::manifest(&common::manifest_id('1'), None);
    manifest.tables = vec![table("orders", "1"), table("by_month", "2")];
    let schema = json!({"relations": [{"source": "orders"}, {"source": "by_month"}]});
    let withdrawn = BTreeSet::from(["by_month".to_owned()]);
    let state = catalog_state(&id, &id, &manifest.tables[..1], &BTreeMap::new()).unwrap();
    assert!(check_live_relations_withdrawn(&schema, &state, &manifest, &withdrawn).is_ok());

    // Listed though withdrawn: `MG-0208`.
    let listed = catalog_state(&id, &id, &manifest.tables, &BTreeMap::new()).unwrap();
    let error =
        check_live_relations_withdrawn(&schema, &listed, &manifest, &withdrawn).unwrap_err();
    assert_eq!(
        error,
        DocumentError::WithdrawnListed {
            relation: "by_month".to_owned()
        }
    );
    assert_eq!(error.code(), Some("MG-0208"));
}
