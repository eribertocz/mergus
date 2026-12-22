//! The CAT-8 rules of a `catalog_state` that Menura `validate` does not check, checked by
//! Mergus against the `catalog_schema` the state names (MG-REQ-0210.3): CAT-8.1, CAT-8.4 and
//! CAT-8.6.

use std::collections::BTreeSet;

use mergus_contracts::names::catalog::{GRAIN, PARTITIONS, PERIOD, RELATIONS, SOURCE, VERSIONS};
use mergus_contracts::time::Grain;
use serde_json::Value;

use super::error::DocumentError;

/// The key of the list of checks.
const CHECKS: &str = "checks";

/// The key of the versions a check read.
const VERIFIED: &str = "verified";

/// Checks the CAT-8 rules of the `catalog_state` `state` against `schema`, the
/// `catalog_schema` it names (MG-REQ-0210.3): each `source` appears once (CAT-8.1) and is a
/// relation of `schema` (CAT-8.4); each period is in the canonical form of its grain, names a
/// real date or ISO week, and is not repeated in its list, and in `checks[].verified` each pair
/// of `source` and period appears once (CAT-8.6).
///
/// # Errors
///
/// Fails with [`DocumentError::StateRule`] at the first rule that does not hold.
pub fn check_state_rules(state: &Value, schema: &Value) -> Result<(), DocumentError> {
    let known: BTreeSet<&str> = list(schema, RELATIONS).filter_map(source).collect();
    let mut seen = BTreeSet::new();
    for relation in list(state, RELATIONS) {
        let name = source(relation).unwrap_or_default();
        if !seen.insert(name) {
            return Err(broken(
                name,
                "CAT-8.1",
                "its `source` appears more than once",
            ));
        }
        if !known.contains(name) {
            return Err(broken(
                name,
                "CAT-8.4",
                "it is not a relation of the schema",
            ));
        }
        partitions(name, relation)?;
    }
    for check in list(state, CHECKS) {
        let mut pairs = BTreeSet::new();
        for entry in list(check, VERIFIED) {
            let name = source(entry).unwrap_or_default();
            let period = entry.get(PERIOD).and_then(Value::as_str);
            if let Some(period) = period {
                canonical(name, period, Grain::of_shape(period))?;
            }
            if !pairs.insert((name, period)) {
                return Err(broken(
                    name,
                    "CAT-8.6",
                    "a check verifies the same source and period twice",
                ));
            }
        }
    }
    Ok(())
}

/// CAT-8.6 for the `partitions` of `relation`: each period in the canonical form of the
/// declared grain, a real date or ISO week, and listed once.
fn partitions(name: &str, relation: &Value) -> Result<(), DocumentError> {
    let Some(partitions) = relation.get(PARTITIONS) else {
        return Ok(());
    };
    let declared = partitions
        .get(GRAIN)
        .and_then(Value::as_str)
        .and_then(Grain::named);
    let mut periods = BTreeSet::new();
    for version in list(partitions, VERSIONS) {
        let period = version
            .get(PERIOD)
            .and_then(Value::as_str)
            .unwrap_or_default();
        canonical(name, period, declared)?;
        if !periods.insert(period) {
            return Err(broken(
                name,
                "CAT-8.6",
                &format!("the period `{period}` is listed twice"),
            ));
        }
    }
    Ok(())
}

/// CAT-8.6: `period` is in the canonical form of `expected` and names a real date or week.
fn canonical(name: &str, period: &str, expected: Option<Grain>) -> Result<(), DocumentError> {
    if expected.is_some_and(|grain| grain.parse(period).is_some()) {
        Ok(())
    } else {
        Err(broken(
            name,
            "CAT-8.6",
            &format!(
                "the period `{period}` is not a real period in the canonical form of its grain"
            ),
        ))
    }
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn source(value: &Value) -> Option<&str> {
    value.get(SOURCE).and_then(Value::as_str)
}

fn broken(relation: &str, rule: &'static str, reason: &str) -> DocumentError {
    DocumentError::StateRule {
        relation: relation.to_owned(),
        rule,
        reason: reason.to_owned(),
    }
}
