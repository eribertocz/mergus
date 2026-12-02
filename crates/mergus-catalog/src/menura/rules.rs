//! The CAT-8 rules of a `catalog_state` that Menura `validate` does not check, checked by
//! Mergus against the `catalog_schema` the state names (MG-REQ-0210.3): CAT-8.1, CAT-8.4 and
//! CAT-8.6.

use std::collections::BTreeSet;

use mergus_contracts::names::catalog::{
    GRAIN, PARTITIONS, PERIOD, RELATIONS, SOURCE, VERSIONS, grain,
};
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

/// The grain of a period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grain {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

impl Grain {
    fn named(name: &str) -> Option<Self> {
        match name {
            grain::DAY => Some(Self::Day),
            grain::WEEK => Some(Self::Week),
            grain::MONTH => Some(Self::Month),
            grain::QUARTER => Some(Self::Quarter),
            grain::YEAR => Some(Self::Year),
            _ => None,
        }
    }

    /// The grain the shape of `period` denotes: `YYYY`, `YYYY-Qn`, `YYYY-MM`, `YYYY-Www` or
    /// `YYYY-MM-DD`.
    fn of_shape(period: &str) -> Option<Self> {
        match (period.len(), period.as_bytes().get(5)) {
            (4, _) => Some(Self::Year),
            (7, Some(b'Q')) => Some(Self::Quarter),
            (8, Some(b'W')) => Some(Self::Week),
            (7, _) => Some(Self::Month),
            (10, _) => Some(Self::Day),
            _ => None,
        }
    }
}

/// CAT-8.6: `period` is in the canonical form of `expected` and names a real date or week.
fn canonical(name: &str, period: &str, expected: Option<Grain>) -> Result<(), DocumentError> {
    if expected.is_some() && valid(period, expected) {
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

fn valid(period: &str, expected: Option<Grain>) -> bool {
    let parts: Vec<&str> = period.split('-').collect();
    let number = |text: &str, len: usize| {
        (text.len() == len && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let Some(year) = parts.first().and_then(|text| number(text, 4)) else {
        return false;
    };
    match (expected, parts.as_slice()) {
        (Some(Grain::Year), [_]) => true,
        (Some(Grain::Quarter), [_, quarter]) => {
            matches!(quarter.strip_prefix('Q'), Some("1" | "2" | "3" | "4"))
        }
        (Some(Grain::Week), [_, week]) => week
            .strip_prefix('W')
            .and_then(|week| number(week, 2))
            .is_some_and(|week| week >= 1 && week <= weeks_in(year)),
        (Some(Grain::Month), [_, month]) => {
            number(month, 2).is_some_and(|month| (1..=12).contains(&month))
        }
        (Some(Grain::Day), [_, month, day]) => match (number(month, 2), number(day, 2)) {
            (Some(month), Some(day)) => {
                (1..=12).contains(&month) && day >= 1 && day <= days_in(year, month)
            }
            _ => false,
        },
        _ => false,
    }
}

fn leap(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in(year: u32, month: u32) -> u32 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The weekday of January 1 of `year`, 0 for Sunday (Sakamoto's method).
fn new_year_weekday(year: u32) -> u32 {
    let y = year - 1;
    (y + y / 4 - y / 100 + y / 400 + 1) % 7
}

/// The number of ISO weeks of `year`: 53 when it starts on a Thursday, or on a Wednesday in a
/// leap year; otherwise 52.
fn weeks_in(year: u32) -> u32 {
    if year == 0 {
        return 52;
    }
    match new_year_weekday(year) {
        4 => 53,
        3 if leap(year) => 53,
        _ => 52,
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
