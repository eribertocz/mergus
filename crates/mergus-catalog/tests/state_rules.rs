//! MG-REQ-0210.3: Mergus checks the CAT-8 rules of a `catalog_state` that Menura `validate`
//! does not check, against the `catalog_schema` the state names.

#![cfg(test)]

use mergus_catalog::{DocumentError, check_state_rules};
use serde_json::{Value, json};

fn schema() -> Value {
    json!({"relations": [{"source": "orders"}, {"source": "sales"}]})
}

fn state(relations: Value, verified: Value) -> Value {
    json!({
        "relations": relations,
        "checks": [{"target": "orders", "check": "orphan_keys", "verified": verified}],
    })
}

fn partitioned(grain: &str, periods: &[&str]) -> Value {
    let versions: Vec<Value> = periods
        .iter()
        .map(|period| json!({"period": period, "version": {"origin": "o", "snapshot": "1"}}))
        .collect();
    json!({"source": "sales", "partitions": {"column": "d", "grain": grain, "versions": versions}})
}

/// The rule a state breaks, or `None` when it keeps every rule.
fn broken(state: &Value) -> Option<(String, &'static str)> {
    match check_state_rules(state, &schema()) {
        Ok(()) => None,
        Err(DocumentError::StateRule { relation, rule, .. }) => Some((relation, rule)),
        Err(other) => panic!("unexpected error {other}"),
    }
}

#[test]
fn mg_req_0210_state_cat8_rules_checked() {
    let orders = json!({"source": "orders"});
    let verified = json!([{"source": "sales", "period": "2026-02"}, {"source": "orders"}]);
    let valid = state(
        json!([orders, partitioned("month", &["2026-01", "2026-02"])]),
        verified.clone(),
    );
    assert_eq!(broken(&valid), None);

    // CAT-8.1 and CAT-8.4.
    let twice = state(json!([orders, orders]), json!([]));
    assert_eq!(broken(&twice), Some(("orders".to_owned(), "CAT-8.1")));
    let unknown = state(json!([{"source": "refunds"}]), json!([]));
    assert_eq!(broken(&unknown), Some(("refunds".to_owned(), "CAT-8.4")));

    // In `checks[].verified`, the grain its shape denotes, and each pair once.
    let not_real = state(
        json!([]),
        json!([{"source": "sales", "period": "2026-02-30"}]),
    );
    assert_eq!(broken(&not_real), Some(("sales".to_owned(), "CAT-8.6")));
    let pair = json!({"source": "sales", "period": "2026-W05"});
    let pairs = state(json!([]), json!([pair, pair]));
    assert_eq!(broken(&pairs), Some(("sales".to_owned(), "CAT-8.6")));
    assert_eq!(
        check_state_rules(&twice, &schema()).unwrap_err().code(),
        Some("MG-0211")
    );
}

/// CAT-8.6: the canonical form of the declared grain, a real date or ISO week, listed once.
#[test]
fn mg_req_0210_state_periods_are_canonical() {
    for (grain, period) in [
        ("month", "2026-13"),
        ("month", "2026-01-01"),
        ("day", "2026-02-29"),
        ("day", "2026-04-31"),
        ("week", "2026-W54"),
        ("week", "2025-W53"),
        ("quarter", "2026-Q5"),
        ("year", "26"),
    ] {
        let state = state(json!([partitioned(grain, &[period])]), json!([]));
        assert_eq!(
            broken(&state),
            Some(("sales".to_owned(), "CAT-8.6")),
            "{grain} {period}"
        );
    }
    for (grain, period) in [
        ("day", "2024-02-29"),
        ("week", "2026-W53"),
        ("week", "2020-W53"),
        ("quarter", "2026-Q4"),
        ("year", "2026"),
    ] {
        let state = state(json!([partitioned(grain, &[period])]), json!([]));
        assert_eq!(broken(&state), None, "{grain} {period}");
    }
    let repeated = state(
        json!([partitioned("month", &["2026-01", "2026-01"])]),
        json!([]),
    );
    assert_eq!(broken(&repeated), Some(("sales".to_owned(), "CAT-8.6")));
}
