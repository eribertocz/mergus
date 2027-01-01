//! MG-REQ-0157: a check that a declaration writes reads as that check.

#![cfg(test)]

use mergus_quality::{Action, Test, read_checks};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::common::{orders, watching};

const COLUMNS: [&str; 3] = ["id: int64", "note: string", "at: timestamp"];

/// A check as JSON, which is YAML too, and whether it only warns.
fn checks() -> impl Strategy<Value = (Value, bool)> {
    let edges = (any::<i32>(), any::<i32>());
    let check = prop_oneof![
        proptest::collection::vec(
            "[^\u{0}-\u{1f}\u{7f}-\u{9f}\u{2028}\u{2029}\u{feff}]{0,8}",
            1..5
        )
        .prop_map(|values| json!({ "type": "allowed", "column": "note", "values": values })),
        edges.prop_map(|(one, two)| {
            json!({ "type": "range", "column": "id", "min": one.min(two), "max": one.max(two) })
        }),
        (0_u32..1_000_000).prop_map(|min| json!({ "type": "rows", "min": min })),
        Just(json!({
            "type": "reference", "columns": ["id"],
            "to": { "table": "raw.customers", "columns": ["id"] }
        })),
    ];
    (check, any::<bool>())
}

/// What `test` compares with, as text.
fn compared(test: &Test) -> Vec<String> {
    let values = match test {
        Test::Allowed { values, .. } => values.iter().collect(),
        Test::Range { min, max, .. } | Test::Rows { min, max } => min.iter().chain(max).collect(),
        _ => Vec::new(),
    };
    let values = values.into_iter().flat_map(|literal| &literal.values);
    values
        .map(|value| match value {
            mergus_ports::SqlValue::Text(text) => text.clone(),
            other => panic!("{other:?} is not bound as text"),
        })
        .collect()
}

proptest! {
    #[test]
    fn mg_req_0157_checks_round_trip((check, warns) in checks()) {
        let mut written = check.clone();
        if warns {
            written["severity"] = json!("warn");
        }
        let declaration = orders(&COLUMNS, &format!("checks: [{written}]\n"), &[]);
        let entries = read_checks(&declaration, &watching(&[])).unwrap();
        prop_assert_eq!(entries.len(), 1);
        let found = &entries[0];
        prop_assert_eq!(found.check.action, if warns { Action::Warn } else { Action::Block });
        let text = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        let values = check["values"].as_array().cloned().unwrap_or_default();
        let edges = ["min", "max"].iter().filter_map(|edge| check.get(edge).cloned());
        let expected: Vec<String> = values.into_iter().chain(edges).map(|it| text(&it)).collect();
        prop_assert_eq!(compared(&found.check.test), expected);
        // The text that reports it is the same check when it is read again.
        let again = orders(&COLUMNS, &format!("checks: [{}]\n", found.text), &[]);
        prop_assert_eq!(&read_checks(&again, &watching(&[])).unwrap(), &entries);
    }

    /// The duration of a `freshness` is its minutes, however it is written.
    #[test]
    fn mg_req_0157_durations_round_trip(minutes in 1..=i64::from(i32::MAX)) {
        let declaration = orders(&COLUMNS, "", &[]);
        let watched = [json!({ "freshness": { "at": format!("{minutes} minutes") } })];
        let entries = read_checks(&declaration, &watching(&watched)).unwrap();
        let expected = Test::Freshness { column: "at".to_owned(), max_minutes: minutes };
        prop_assert_eq!(&entries[0].check.test, &expected);
    }
}
