//! MG-REQ-0237: a summary is declared by its check of kind `summary`, which must give its
//! `coverage_grain` and `base`; its range covers whole periods of the coverage grain, in the
//! canonical form of the base's grain, and binds the build and the check alike.

use mergus_contracts::names::MENURA_INTEGRITY_CHECKS;
use mergus_menura::{
    Grain, IntegrityChecks, RangeError, SummaryRange, bind, bind_summary, summary_range,
};
use mergus_ports::SqlValue;
use serde_json::{Value, json};

fn hash(digit: char) -> String {
    std::iter::repeat_n(digit, 64).collect()
}

#[cfg(test)]
fn read(check: Value) -> Vec<mergus_menura::Check> {
    IntegrityChecks {
        model_hash: hash('a'),
        schema_document_id: "ducklake:prod@1".to_owned(),
        document: json!({
            "contract": MENURA_INTEGRITY_CHECKS,
            "contract_version": "1.5.0",
            "model_hash": hash('a'),
            "dialect": "duckdb",
            "checks": [check],
        }),
    }
    .checks()
    .unwrap()
}

fn periods() -> Value {
    json!([
        {"position": 1, "logical_type": {"kind": "text"}, "binding": "period_from"},
        {"position": 2, "logical_type": {"kind": "text"}, "binding": "period_to"},
        {"position": 3, "logical_type": {"kind": "text"}, "binding": "time_zone"},
    ])
}

fn summary_check() -> Value {
    json!({
        "check_id": "by_month",
        "kind": "summary",
        "target": "orders_by_month",
        "definition_hash": hash('b'),
        "sql": "SELECT 1 WHERE ? <= ? AND ? = 'UTC' AND FALSE",
        "parameters": periods(),
        "sources": ["orders", "orders_by_month"],
        "build": {"sql": "SELECT 1 AS n", "parameters": periods(), "columns": ["n"]},
        "coverage_grain": "month",
        "base": "orders",
    })
}

fn range(from: &str, to: &str, coverage_from: &str, coverage_to: &str) -> SummaryRange {
    SummaryRange {
        period_from: from.to_owned(),
        period_to: to.to_owned(),
        coverage_from: coverage_from.to_owned(),
        coverage_to: coverage_to.to_owned(),
    }
}

#[test]
fn summary_declares_its_name_base_and_coverage() {
    let checks = read(summary_check());
    let summary = checks[0].summary().unwrap();
    assert_eq!(summary.name, "orders_by_month");
    assert_eq!(summary.base, "orders");
    assert_eq!(summary.coverage_grain, Grain::Month);
    assert_eq!(summary.build.columns, ["n"]);

    // A contract before 1.5.0 may omit them; Mergus never infers either (MG-REQ-0237.2).
    for member in ["coverage_grain", "base"] {
        let mut check = summary_check();
        check.as_object_mut().unwrap().remove(member);
        let error = read(check)[0].summary().unwrap_err();
        assert_eq!(error.member, member);
        assert_eq!(error.check_id, "by_month");
        assert_eq!(error.target, "orders_by_month");
        assert!(error.to_string().contains(member), "{error}");
    }
}

#[test]
fn range_covers_whole_coverage_periods() {
    // Days widened to whole months (MG-REQ-0237.4).
    let days = ["2026-01-15", "2026-03-02", "2026-02-10"];
    assert_eq!(
        summary_range(Grain::Day, Grain::Month, days).unwrap(),
        Some(range("2026-01-01", "2026-03-31", "2026-01", "2026-03"))
    );
    // Days widened to ISO weeks, across a year.
    assert_eq!(
        summary_range(Grain::Day, Grain::Week, ["2025-12-31", "2026-01-05"]).unwrap(),
        Some(range("2025-12-29", "2026-01-11", "2026-W01", "2026-W02"))
    );
    // Months widened to quarters, and to years.
    assert_eq!(
        summary_range(Grain::Month, Grain::Quarter, ["2026-05", "2026-02"]).unwrap(),
        Some(range("2026-01", "2026-06", "2026-Q1", "2026-Q2"))
    );
    assert_eq!(
        summary_range(Grain::Quarter, Grain::Year, ["2024-Q3"]).unwrap(),
        Some(range("2024-Q1", "2024-Q4", "2024", "2024"))
    );
    assert_eq!(
        summary_range(Grain::Week, Grain::Week, ["2025-W53", "2020-W53"]).unwrap_err(),
        RangeError::Period {
            period: "2025-W53".to_owned(),
            grain: Grain::Week
        }
    );
    assert_eq!(
        summary_range(Grain::Week, Grain::Week, ["2020-W53"]).unwrap(),
        Some(range("2020-W53", "2020-W53", "2020-W53", "2020-W53"))
    );
    // No period: nothing to build over.
    assert_eq!(summary_range(Grain::Day, Grain::Year, []).unwrap(), None);
}

#[test]
fn range_needs_exact_grouping() {
    // Menura SUM-3.4 (MG-REQ-0237.5).
    for (grain, coverage) in [
        (Grain::Week, Grain::Month),
        (Grain::Week, Grain::Year),
        (Grain::Month, Grain::Week),
        (Grain::Quarter, Grain::Month),
        (Grain::Year, Grain::Quarter),
    ] {
        assert_eq!(
            summary_range(grain, coverage, ["2026"]).unwrap_err(),
            RangeError::Grain { grain, coverage }
        );
    }
    assert!(Grain::Day.groups_into(Grain::Week));
    assert!(Grain::Month.groups_into(Grain::Year));
}

#[test]
fn build_and_check_bind_the_same_periods() {
    let check = &read(summary_check())[0];
    let range = range("2026-01-01", "2026-03-31", "2026-01", "2026-03");
    let expected = vec![
        SqlValue::Text("2026-01-01".to_owned()),
        SqlValue::Text("2026-03-31".to_owned()),
        SqlValue::Text("UTC".to_owned()),
    ];
    let build = check.build.as_ref().unwrap();
    assert_eq!(
        bind_summary(&build.parameters, Some(&range)).unwrap(),
        expected
    );
    assert_eq!(
        bind_summary(&check.parameters, Some(&range)).unwrap(),
        expected
    );
    // With no period, the periods are NULL; outside a summary they cannot be bound.
    assert_eq!(
        bind_summary(&check.parameters, None).unwrap()[..2],
        [SqlValue::Null, SqlValue::Null]
    );
    assert!(bind(&check.parameters).is_err());
}
