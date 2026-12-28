//! One test of the tables `[<model>.checks]` and `[<model>.warnings]` (MG-REQ-0806): the table
//! of that test alone, such as `{ "not_null": "*_id" }`, as `mergus-project` reads it.

use mergus_contracts::{Text, text};
use std::collections::BTreeSet;

use mergus_contracts::time::{Interval, Unit};
use mergus_ports::{PortError, SqlValue};
use mergus_project::is_valid_name;
use serde_json::Value;

use super::item::Item;
use super::{CheckContext, expression};
use crate::{Action, Check, CheckError, Test};

/// The key of the SQL conditions (MG-REQ-0806.4).
pub(super) const EXPECT: &str = "expect";

/// The form of the key `test`, shown by a malformed test.
fn usage(test: &str) -> &'static str {
    match test {
        "not_null" => "not_null = [\"<column or GLOB pattern>\", ...]",
        "unique" => "unique = [\"<column>\", [\"<column>\", \"<column>\"], ...]",
        "accepted_values" => "accepted_values = { <column> = [<literal>, ...] }",
        "relationship" => "relationship = { <column> = \"<model>.<column>\" }",
        "row_count_change" => "row_count_change = <number>",
        "freshness" => "freshness = { <column> = \"<duration>\" }",
        _ => "expect = [\"<sql boolean>\", ...]",
    }
}

/// The text of the test `value`: the TOML of that item alone (MG-REQ-0806.5).
pub(crate) fn text(value: &Value) -> String {
    Item::of_value(value).map_or_else(|| value.to_string(), |item| item.text())
}

/// Reads the test `value` of the table of `action`.
///
/// The outer result fails only when the parser cannot be reached; the inner one says whether
/// the test is valid.
///
/// # Errors
///
/// Fails with the [`PortError`] of the parser. The inner error is [`CheckError::Malformed`] for
/// an item that does not fit its key, [`CheckError::NonDeterministic`] for an `expect` that
/// calls a clock or random function such as `current_date` or `now()`, and
/// [`CheckError::OutsideRow`] for one that reads outside the row it tests (MG-REQ-0807).
pub fn parse_check(
    value: &Value,
    action: Action,
    context: &CheckContext<'_>,
) -> Result<Result<Check, CheckError>, PortError> {
    let entry = text(value);
    let item = Item::of_value(value);
    let malformed = |reason: Text| CheckError::Malformed {
        entry: entry.clone(),
        reason,
        expected: usage(item.as_ref().map_or(EXPECT, |item| item.test.as_str())),
    };
    let Some(item) = &item else {
        return Ok(Err(malformed(text!("quality-not-one-test"))));
    };
    let test = match build(item, context.models) {
        Ok(Test::Expr { sql, .. }) => match expression(&entry, &sql, context, &malformed)? {
            Ok(test) => test,
            Err(error) => return Ok(Err(error)),
        },
        Ok(test) => test,
        Err(reason) => return Ok(Err(malformed(reason))),
    };
    Ok(Ok(Check { action, test }))
}

/// The model of `models` that the test `value` names: that of its `relationship`.
pub(crate) fn named(value: &Value, models: &BTreeSet<String>) -> Option<String> {
    match build(&Item::of_value(value)?, models) {
        Ok(Test::Relationship { model, .. }) => Some(model),
        _ => None,
    }
}

/// The test of `item`, its SQL not yet checked, or what is wrong with it; the models of the
/// project are `models`.
fn build(item: &Item, models: &BTreeSet<String>) -> Result<Test, Text> {
    let of_item = || column(item.column.as_deref().unwrap_or_default());
    match (item.test.as_str(), &item.value) {
        ("not_null", Value::String(pattern)) if !pattern.is_empty() => Ok(Test::NotNull {
            pattern: pattern.clone(),
        }),
        ("unique", Value::String(name)) => Ok(Test::Unique {
            columns: vec![column(name)?],
        }),
        ("unique", Value::Array(names)) if !names.is_empty() => Ok(Test::Unique {
            columns: names
                .iter()
                .map(|name| column(name.as_str().ok_or_else(wrong)?))
                .collect::<Result<_, _>>()?,
        }),
        ("accepted_values", Value::Array(values)) if !values.is_empty() => {
            Ok(Test::AcceptedValues {
                column: of_item()?,
                values: values.iter().map(literal).collect::<Result<_, _>>()?,
            })
        }
        ("relationship", Value::String(target)) => relationship(of_item()?, target, models),
        ("freshness", Value::String(text)) => Ok(Test::Freshness {
            column: of_item()?,
            max_minutes: minutes(text).ok_or_else(|| text!("quality-not-a-duration"))?,
        }),
        ("row_count_change", Value::Number(max)) => Ok(Test::RowCountChange {
            max_percent: max
                .as_f64()
                .filter(|max| *max >= 0.0)
                .ok_or_else(|| text!("quality-not-a-percentage"))?,
        }),
        (EXPECT, Value::String(sql)) => Ok(Test::Expr {
            sql: sql.clone(),
            parameters: Vec::new(),
        }),
        _ => Err(wrong()),
    }
}

/// What is wrong with a value of another type, or an empty one.
fn wrong() -> Text {
    text!("quality-wrong-value")
}

/// The `relationship` of the column `of_table` with `target`, `<model>.<column>`.
fn relationship(of_table: String, target: &str, models: &BTreeSet<String>) -> Result<Test, Text> {
    let Some((model, model_column)) = target.split_once('.') else {
        return Err(text!("quality-not-model-column"));
    };
    if !is_valid_name(model) {
        return Err(text!("quality-not-a-model", model));
    }
    if !models.contains(model) {
        return Err(text!("quality-no-model", model));
    }
    Ok(Test::Relationship {
        column: of_table,
        model: model.to_owned(),
        model_column: column(model_column)?,
    })
}

/// The column `name`, `[A-Za-z_][A-Za-z0-9_]*`.
fn column(name: &str) -> Result<String, Text> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let valid =
        name.starts_with(|first: char| !first.is_ascii_digit()) && name.chars().all(allowed);
    if valid {
        Ok(name.to_owned())
    } else if name.contains('*') {
        Err(text!("quality-wildcard", name))
    } else {
        Err(text!("quality-not-a-column", name))
    }
}

/// A string, a number or a boolean: a number is a `BIGINT` when it is an integer that fits, a
/// `DOUBLE` otherwise.
fn literal(value: &Value) -> Result<SqlValue, Text> {
    let number = |value: &Value| {
        let integer = value.as_i64().map(SqlValue::Integer);
        integer.or_else(|| value.as_f64().map(SqlValue::Double))
    };
    match value {
        Value::String(text) => Ok(SqlValue::Text(text.clone())),
        Value::Bool(flag) => Ok(SqlValue::Boolean(*flag)),
        other => number(other).ok_or_else(|| text!("quality-value-not-literal")),
    }
}

/// The minutes of the duration `text`, in minutes, hours or days (MG-REQ-0384.1).
fn minutes(text: &str) -> Option<i64> {
    let read = Interval::parse(text).filter(|read| read.shortest_unit() >= Unit::Minute)?;
    i64::try_from(read.duration().as_secs() / Unit::Minute.seconds()).ok()
}
