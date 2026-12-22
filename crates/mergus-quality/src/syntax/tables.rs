//! The list form of `checks` written as the tables that replace it (MG-REQ-0806.6).

use mergus_ports::PortError;
use serde_json::{Map, Value};

use super::item::{Item, items, toml};
use super::{CheckContext, parse_check, table};
use crate::Action;

/// The most characters of a line before its value takes one line per item.
const LINE: usize = 100;

/// The keys of a table of tests, in the order they are written.
const KEYS: [&str; 7] = [
    "not_null",
    "unique",
    "accepted_values",
    "relationship",
    "freshness",
    "row_count_change",
    table::EXPECT,
];

/// The tables that replace a list of `checks`: the lines of each, none when it has no test.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestTables {
    /// The lines of `[<model>.checks]`.
    pub checks: Vec<String>,
    /// The lines of `[<model>.warnings]`.
    pub warnings: Vec<String>,
}

/// What the entries of a list of `checks` become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rewritten {
    /// The tables that hold every test of the list.
    Tables(TestTables),
    /// The entries the tables cannot hold, as written, in the order of the list.
    Refused(Vec<String>),
    /// Some entry is not valid, which the validation of the project reports.
    Invalid,
}

/// Writes `entries`, a list of `checks`, as tables (MG-REQ-0806.6). Two entries of one action
/// on one column that a table cannot hold, two different `accepted_values`, `freshness` or
/// `row_count_change`, are refused.
///
/// # Errors
///
/// Fails with the [`PortError`] of the parser of `context`.
pub fn rewrite_checks(
    entries: &[&str],
    context: &CheckContext<'_>,
) -> Result<Rewritten, PortError> {
    let mut read: Vec<(&str, Action, Item)> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for entry in entries {
        let Ok(check) = parse_check(entry, context)? else {
            return Ok(Rewritten::Invalid);
        };
        for item in items(&check, context.parser)? {
            // A `range` on a column named like a clock function is not an expression.
            if table::parse(&item.value(), check.action, context)?.is_err() {
                refused.push((*entry).to_owned());
                continue;
            }
            for (other, action, known) in &read {
                if *action == check.action && clash(known, &item) {
                    refused.extend([(*other).to_owned(), (*entry).to_owned()]);
                }
            }
            let known = read
                .iter()
                .any(|(_, action, known)| *action == check.action && *known == item);
            if !known {
                read.push((entry, check.action, item));
            }
        }
    }
    if !refused.is_empty() {
        let refused = entries
            .iter()
            .filter(|entry| refused.iter().any(|one| one == *entry));
        return Ok(Rewritten::Refused(
            refused.map(|entry| (*entry).to_owned()).collect(),
        ));
    }
    let of = |action: Action| {
        let items: Vec<&Item> = read
            .iter()
            .filter(|(_, of, _)| *of == action)
            .map(|(_, _, item)| item)
            .collect();
        lines(&items)
    };
    Ok(Rewritten::Tables(TestTables {
        checks: of(Action::Block),
        warnings: of(Action::Warn),
    }))
}

/// Whether one table cannot hold both `left` and `right`.
fn clash(left: &Item, right: &Item) -> bool {
    matches!(
        left.test.as_str(),
        "accepted_values" | "freshness" | "row_count_change"
    ) && left.test == right.test
        && left.column == right.column
        && left.value != right.value
}

/// The lines of the table that holds `items`.
fn lines(items: &[&Item]) -> Vec<String> {
    let mut lines = Vec::new();
    for test in KEYS {
        let of_test: Vec<&Item> = items
            .iter()
            .copied()
            .filter(|item| item.test == test)
            .collect();
        let Some(first) = of_test.first() else {
            continue;
        };
        if first.column.is_some() {
            lines.extend(by_column(test, &of_test));
        } else if test == "row_count_change" {
            lines.push(first.text());
        } else {
            let values = of_test.iter().map(|item| item.value.clone()).collect();
            lines.extend(list(test, values));
        }
    }
    lines
}

/// The line of a list of tests, or one line per test when it would be too long.
fn list(test: &str, values: Vec<Value>) -> Vec<String> {
    let line = format!("{test} = {}", toml(&Value::Array(values.clone())));
    if line.chars().count() <= LINE {
        return vec![line];
    }
    let mut lines = vec![format!("{test} = [")];
    lines.extend(values.iter().map(|value| format!("  {},", toml(value))));
    lines.push("]".to_owned());
    lines
}

/// The line of the tests of `items` by column, or one line per column when it would be too
/// long.
fn by_column(test: &str, items: &[&Item]) -> Vec<String> {
    let mut columns: Vec<(String, Vec<Value>)> = Vec::new();
    for item in items {
        let column = item.column.clone().unwrap_or_default();
        match columns.iter_mut().find(|(known, _)| *known == column) {
            Some((_, values)) => values.push(item.value.clone()),
            None => columns.push((column, vec![item.value.clone()])),
        }
    }
    let columns: Vec<(String, Value)> = columns
        .into_iter()
        .map(|(column, mut values)| {
            let value = if values.len() == 1 {
                values.remove(0)
            } else {
                Value::Array(values)
            };
            (column, value)
        })
        .collect();
    let written: Vec<String> = columns
        .iter()
        .map(|(column, value)| format!("{} = {}", super::item::key(column), toml(value)))
        .collect();
    let line = format!("{test} = {{ {} }}", written.join(", "));
    if line.chars().count() <= LINE {
        return vec![line];
    }
    written
        .iter()
        .map(|entry| format!("{test}.{entry}"))
        .collect()
}

impl Item {
    /// The table of this item alone, as [`Item::of_value`] reads it.
    fn value(&self) -> Value {
        let value = match &self.column {
            Some(column) => Value::Object(Map::from_iter([(column.clone(), self.value.clone())])),
            None => self.value.clone(),
        };
        Value::Object(Map::from_iter([(self.test.clone(), value)]))
    }
}
