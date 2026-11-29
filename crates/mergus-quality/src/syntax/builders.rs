//! The arguments each test takes (the table of `quality/tests.md`).

use mergus_ports::SqlValue;
use mergus_project::is_valid_name;

use super::arguments::{Argument, Value};
use crate::Test;

/// The usage of `test`, shown by a malformed entry.
pub(crate) fn usage(test: &str) -> &'static str {
    match test {
        "not_null" => "not_null(<column or pattern>, ...)",
        "unique" => "unique(<column>, ...)",
        "accepted_values" => "accepted_values(<column>, [<value>, ...])",
        "range" => "range(<column>, min=<value>, max=<value>)",
        "relationship" => "relationship(<column>, <model>.<column>)",
        "expr" => "expr('<sql boolean>')",
        "row_count_change" => "row_count_change(max=<percent>)",
        _ => "freshness(<column>, max=<duration>)",
    }
}

/// Builds `test` from its arguments, or returns `None` when they do not fit it.
pub(crate) fn build(test: &str, arguments: &[Argument]) -> Option<Test> {
    let (positional, named) = split(arguments)?;
    match (test, positional.as_slice(), named.as_slice()) {
        ("not_null", columns @ [_, ..], []) => Some(Test::NotNull {
            columns: columns
                .iter()
                .map(|value| pattern(value))
                .collect::<Option<_>>()?,
        }),
        ("unique", columns @ [_, ..], []) => Some(Test::Unique {
            columns: columns
                .iter()
                .map(|value| column(value))
                .collect::<Option<_>>()?,
        }),
        ("accepted_values", [name, Value::List(values)], []) if !values.is_empty() => {
            Some(Test::AcceptedValues {
                column: column(name)?,
                values: values.iter().map(literal).collect::<Option<_>>()?,
            })
        }
        ("range", [name], bounds @ [_, ..]) => range(name, bounds),
        ("relationship", [name, Value::Word(target)], []) => {
            let (model, model_column) = target.split_once('.')?;
            Some(Test::Relationship {
                column: column(name)?,
                model: valid(model)?,
                model_column: valid(model_column)?,
            })
        }
        ("expr", [Value::Text(sql)], []) if !sql.trim().is_empty() => {
            Some(Test::Expr { sql: sql.clone() })
        }
        ("row_count_change", [], [("max", max)]) => Some(Test::RowCountChange {
            max_percent: percent(max)?,
        }),
        ("freshness", [name], [("max", max)]) => Some(Test::Freshness {
            column: column(name)?,
            max_minutes: duration(max)?,
        }),
        _ => None,
    }
}

/// The positional values, then the named ones.
type Split<'a> = (Vec<&'a Value>, Vec<(&'a str, &'a Value)>);

/// Splits the arguments into positional ones followed by named ones, each name once.
fn split(arguments: &[Argument]) -> Option<Split<'_>> {
    let mut positional = Vec::new();
    let mut named: Vec<(&str, &Value)> = Vec::new();
    for argument in arguments {
        match &argument.name {
            None if named.is_empty() => positional.push(&argument.value),
            None => return None,
            Some(name) if named.iter().any(|(seen, _)| seen == name) => return None,
            Some(name) => named.push((name.as_str(), &argument.value)),
        }
    }
    Some((positional, named))
}

fn range(name: &Value, bounds: &[(&str, &Value)]) -> Option<Test> {
    let mut min = None;
    let mut max = None;
    for (bound, value) in bounds {
        let slot = match *bound {
            "min" => &mut min,
            "max" => &mut max,
            _ => return None,
        };
        *slot = Some(literal(value)?);
    }
    Some(Test::Range {
        column: column(name)?,
        min,
        max,
    })
}

fn valid(name: &str) -> Option<String> {
    is_valid_name(name).then(|| name.to_owned())
}

fn column(value: &Value) -> Option<String> {
    match value {
        Value::Word(word) => valid(word),
        _ => None,
    }
}

/// A column, or a pattern whose `*` matches any text, such as `*_id`.
fn pattern(value: &Value) -> Option<String> {
    let Value::Word(word) = value else {
        return None;
    };
    if !word.contains('*') {
        return valid(word);
    }
    let letters = word.replace('*', "");
    let allowed = word
        .chars()
        .all(|c| c == '*' || c == '_' || c.is_ascii_lowercase() || c.is_ascii_digit());
    (allowed && !letters.is_empty()).then(|| word.clone())
}

/// A string, a number or `true` / `false`.
fn literal(value: &Value) -> Option<SqlValue> {
    match value {
        Value::Text(text) => Some(SqlValue::Text(text.clone())),
        Value::Word(word) if word == "true" => Some(SqlValue::Boolean(true)),
        Value::Word(word) if word == "false" => Some(SqlValue::Boolean(false)),
        Value::Number(number) => number
            .parse::<i64>()
            .map(SqlValue::Integer)
            .ok()
            .or_else(|| finite(number).map(SqlValue::Double)),
        _ => None,
    }
}

fn finite(number: &str) -> Option<f64> {
    let digits = number.trim_start_matches('-');
    let plain = digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && !digits.starts_with('.')
        && !digits.ends_with('.');
    number
        .parse::<f64>()
        .ok()
        .filter(|value| plain && value.is_finite())
}

/// A percentage from 0, written with or without `%`.
fn percent(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) | Value::Percent(number) => {
            finite(number).filter(|value| *value >= 0.0)
        }
        _ => None,
    }
}

/// A duration written as the option `fresh`: a positive integer followed by `m`, `h` or
/// `d`, in minutes.
fn duration(value: &Value) -> Option<i64> {
    let Value::Number(number) = value else {
        return None;
    };
    let (count, unit) = number.split_at(number.len().checked_sub(1)?);
    let minutes = match unit {
        "m" => 1,
        "h" => 60,
        "d" => 1_440,
        _ => return None,
    };
    let valid = !count.starts_with('0') && count.chars().all(|c| c.is_ascii_digit());
    count
        .parse::<i64>()
        .ok()
        .filter(|_| valid)
        .and_then(|count| count.checked_mul(minutes))
}
