//! One test of the tables `[<model>.checks]` and `[<model>.warnings]` (MG-REQ-0806): the table
//! of that test alone, such as `{ "not_null": "*_id" }`, as `mergus-project` reads it.

use mergus_contracts::{Text, text};
use std::collections::BTreeSet;

use mergus_contracts::time::Interval;
use mergus_ports::PortError;
use serde_json::Value;

use super::arguments::{Argument, Value as Written};
use super::item::Item;
use super::{CheckContext, builders, expression};
use crate::{Action, Check, CheckError, Test};

/// The key of the SQL conditions, which replaces `range` and `expr` (MG-REQ-0806.4).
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
/// Fails with the [`PortError`] of the parser. The inner errors are those of
/// [`super::parse_check`].
pub(crate) fn parse(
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
        closest: None,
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
    let column = || Written::Word(item.column.clone().unwrap_or_default());
    let build = |test: &str, arguments: Vec<(Option<&str>, Written)>| {
        let arguments: Vec<Argument> = arguments
            .into_iter()
            .map(|(name, value)| Argument {
                name: name.map(str::to_owned),
                value,
            })
            .collect();
        builders::build(test, &arguments, models)
    };
    match (item.test.as_str(), &item.value) {
        ("not_null", Value::String(pattern)) if !pattern.is_empty() => Ok(Test::NotNull {
            columns: vec![pattern.clone()],
        }),
        ("unique", Value::Array(columns)) => {
            let columns = columns.iter().map(|column| (None, word(column)));
            build("unique", columns.collect())
        }
        ("unique", column) => build("unique", vec![(None, word(column))]),
        ("accepted_values", Value::Array(values)) => {
            let values = Written::List(values.iter().map(literal).collect());
            build("accepted_values", vec![(None, column()), (None, values)])
        }
        ("relationship", target) => {
            build("relationship", vec![(None, column()), (None, word(target))])
        }
        ("freshness", Value::String(text)) => {
            // Each form as the list writes it: `6h` bare, an interval as a string.
            let max = if Interval::parse(text).is_some_and(|max| max.is_deprecated()) {
                Written::Number(text.clone())
            } else {
                Written::Text(text.clone())
            };
            build("freshness", vec![(None, column()), (Some("max"), max)])
        }
        ("row_count_change", max) => build("row_count_change", vec![(Some("max"), literal(max))]),
        (EXPECT, Value::String(sql)) => build("expr", vec![(None, Written::Text(sql.clone()))]),
        _ => Err(text!("quality-wrong-value")),
    }
}

/// A name as an argument.
fn word(value: &Value) -> Written {
    match value {
        Value::String(name) => Written::Word(name.clone()),
        other => literal(other),
    }
}

/// A string, a number or a boolean as an argument.
fn literal(value: &Value) -> Written {
    match value {
        Value::String(text) => Written::Text(text.clone()),
        Value::Number(number) => Written::Number(number.to_string()),
        Value::Bool(flag) => Written::Word(flag.to_string()),
        Value::Array(values) => Written::List(values.iter().map(literal).collect()),
        Value::Null | Value::Object(_) => Written::List(Vec::new()),
    }
}
