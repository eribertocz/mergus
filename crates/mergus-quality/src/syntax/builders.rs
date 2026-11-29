//! The arguments each test takes (MG-REQ-0801.4).

use std::collections::BTreeSet;

use mergus_ports::SqlValue;
use mergus_project::is_valid_name;

use super::arguments::{Argument, Value};
use crate::Test;

/// The usage of `test`, shown by a malformed entry.
pub(crate) fn usage(test: &str) -> &'static str {
    match test {
        "not_null" => "not_null(<pattern>, ...)",
        "unique" => "unique(<column>, ...)",
        "accepted_values" => "accepted_values(<column>, [<literal>, ...])",
        "range" => "range(<column>, min=<number>, max=<number>)",
        "relationship" => "relationship(<column>, <model>.<column>)",
        "expr" => "expr('<sql boolean>')",
        "row_count_change" => "row_count_change(max=<number>[%])",
        _ => "freshness(<column>, max=<duration>)",
    }
}

/// What is wrong with the arguments of an entry.
type Wrong = String;

/// The positional values, then the named ones.
type Split<'a> = (Vec<&'a Value>, Vec<(&'a str, &'a Value)>);

/// Builds `test` from its arguments, the models of the project being `models`.
///
/// # Errors
///
/// Fails with what is wrong when the arguments do not fit the test. The SQL of `expr` is
/// checked by the caller.
pub(crate) fn build(
    test: &str,
    arguments: &[Argument],
    models: &BTreeSet<String>,
) -> Result<Test, Wrong> {
    let (positional, named) = split(arguments)?;
    let allowed: &[&str] = match test {
        "range" => &["min", "max"],
        "row_count_change" | "freshness" => &["max"],
        _ => &[],
    };
    if let Some((name, _)) = named.iter().find(|(name, _)| !allowed.contains(name)) {
        return Err(format!("unknown argument `{name}`"));
    }
    match test {
        "not_null" => Ok(Test::NotNull {
            columns: each(&positional, pattern)?,
        }),
        "unique" => Ok(Test::Unique {
            columns: each(&positional, column)?,
        }),
        "accepted_values" => accepted_values(&positional),
        "range" => range(&positional, &named),
        "relationship" => relationship(&positional, models),
        "expr" => match exactly(&positional, 1)? {
            [Value::Text(sql)] => Ok(Test::Expr {
                sql: sql.clone(),
                parameters: Vec::new(),
            }),
            _ => Err("the condition is not a string in single quotes".to_owned()),
        },
        "row_count_change" => {
            exactly(&positional, 0)?;
            Ok(Test::RowCountChange {
                max_percent: percent(max(&named)?)?,
            })
        }
        _ => freshness(&positional, &named),
    }
}

/// The value of `max`, which the test needs.
fn max<'a>(named: &[(&str, &'a Value)]) -> Result<&'a Value, Wrong> {
    named
        .iter()
        .find(|(name, _)| *name == "max")
        .map(|(_, value)| *value)
        .ok_or_else(|| "missing argument `max`".to_owned())
}

/// One or more positional values, each read by `read`.
fn each(
    values: &[&Value],
    read: fn(&Value) -> Result<String, Wrong>,
) -> Result<Vec<String>, Wrong> {
    if values.is_empty() {
        return Err("missing argument".to_owned());
    }
    values.iter().map(|value| read(value)).collect()
}

fn freshness(positional: &[&Value], named: &[(&str, &Value)]) -> Result<Test, Wrong> {
    let [name] = exactly(positional, 1)? else {
        return Err("missing argument".to_owned());
    };
    Ok(Test::Freshness {
        column: column(name)?,
        max_minutes: duration(max(named)?)?,
    })
}

/// Splits the arguments into positional ones followed by named ones, each name once.
fn split(arguments: &[Argument]) -> Result<Split<'_>, Wrong> {
    let mut positional = Vec::new();
    let mut named: Vec<(&str, &Value)> = Vec::new();
    for argument in arguments {
        match &argument.name {
            None if named.is_empty() => positional.push(&argument.value),
            None => return Err("a positional argument after a keyword argument".to_owned()),
            Some(name) if named.iter().any(|(seen, _)| seen == name) => {
                return Err(format!("repeated argument `{name}`"));
            }
            Some(name) => named.push((name.as_str(), &argument.value)),
        }
    }
    Ok((positional, named))
}

fn exactly<'a, 'b>(values: &'b [&'a Value], count: usize) -> Result<&'b [&'a Value], Wrong> {
    match values.len() {
        n if n < count => Err("missing argument".to_owned()),
        n if n > count => Err("extra argument".to_owned()),
        _ => Ok(values),
    }
}

fn accepted_values(positional: &[&Value]) -> Result<Test, Wrong> {
    match exactly(positional, 2)? {
        [name, Value::List(values)] if !values.is_empty() => Ok(Test::AcceptedValues {
            column: column(name)?,
            values: values.iter().map(literal).collect::<Result<_, _>>()?,
        }),
        _ => Err("the values are not a list `[<literal>, ...]` of one or more literals".to_owned()),
    }
}

fn range(positional: &[&Value], named: &[(&str, &Value)]) -> Result<Test, Wrong> {
    let [name] = exactly(positional, 1)? else {
        return Err("missing argument".to_owned());
    };
    let bound = |key: &str| -> Result<Option<(SqlValue, f64)>, Wrong> {
        named
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| number(value).ok_or_else(|| format!("`{key}` is not a number")))
            .transpose()
    };
    let (min, max) = (bound("min")?, bound("max")?);
    if min.is_none() && max.is_none() {
        return Err("missing argument `min` or `max`".to_owned());
    }
    if let (Some(low), Some(high)) = (&min, &max)
        && exceeds(low, high)
    {
        return Err("`min` exceeds `max`".to_owned());
    }
    Ok(Test::Range {
        column: column(name)?,
        min: min.map(|(value, _)| value),
        max: max.map(|(value, _)| value),
    })
}

/// Whether the bound `low` is above `high`: as integers when both are, so that large
/// integers keep their precision.
fn exceeds(low: &(SqlValue, f64), high: &(SqlValue, f64)) -> bool {
    match (&low.0, &high.0) {
        (SqlValue::Integer(low), SqlValue::Integer(high)) => low > high,
        _ => low.1 > high.1,
    }
}

fn relationship(positional: &[&Value], models: &BTreeSet<String>) -> Result<Test, Wrong> {
    let [name, target] = exactly(positional, 2)? else {
        return Err("missing argument".to_owned());
    };
    let Value::Word(target) = target else {
        return Err("the second argument is not `<model>.<column>`".to_owned());
    };
    let Some((model, model_column)) = target.split_once('.') else {
        return Err("the second argument is not `<model>.<column>`".to_owned());
    };
    if !is_valid_name(model) {
        return Err(format!("`{model}` is not a model name"));
    }
    if !models.contains(model) {
        return Err(format!("model `{model}` does not exist"));
    }
    Ok(Test::Relationship {
        column: column(name)?,
        model: model.to_owned(),
        model_column: column_name(model_column)?,
    })
}

/// Whether `name` is a column, `[A-Za-z_][A-Za-z0-9_]*` (MG-REQ-0801.2), with `*` allowed
/// when `wildcard`.
fn is_column(name: &str, wildcard: bool) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || (wildcard && c == '*');
    name.chars()
        .next()
        .is_some_and(|first| !first.is_ascii_digit() && allowed(first))
        && name.chars().all(allowed)
}

fn column_name(name: &str) -> Result<String, Wrong> {
    if is_column(name, false) {
        Ok(name.to_owned())
    } else if is_column(name, true) {
        Err(format!("a wildcard outside `not_null`: `{name}`"))
    } else {
        Err(format!("`{name}` is not a column"))
    }
}

fn column(value: &Value) -> Result<String, Wrong> {
    match value {
        Value::Word(word) => column_name(word),
        Value::Number(text) => Err(format!("`{text}` is not a column")),
        _ => Err("a column is not a bare name".to_owned()),
    }
}

/// A column in which `*` matches any run of characters, such as `*_id`.
fn pattern(value: &Value) -> Result<String, Wrong> {
    match value {
        Value::Word(word) if is_column(word, true) => Ok(word.clone()),
        Value::Word(word) | Value::Number(word) => {
            Err(format!("`{word}` is not a column or pattern"))
        }
        _ => Err("a pattern is not a bare name".to_owned()),
    }
}

/// A string, a number or `true` / `false` without case (MG-REQ-0801.3).
fn literal(value: &Value) -> Result<SqlValue, Wrong> {
    match value {
        Value::Text(text) => Ok(SqlValue::Text(text.clone())),
        Value::Word(word) if word.eq_ignore_ascii_case("true") => Ok(SqlValue::Boolean(true)),
        Value::Word(word) if word.eq_ignore_ascii_case("false") => Ok(SqlValue::Boolean(false)),
        other => number(other)
            .map(|(value, _)| value)
            .ok_or_else(|| "a value is not a literal".to_owned()),
    }
}

/// A number `-?digits(.digits)?([eE][+-]?digits)?`, as a `BIGINT` when it is an integer that
/// fits, as a `DOUBLE` otherwise, with its value.
fn number(value: &Value) -> Option<(SqlValue, f64)> {
    let Value::Number(text) = value else {
        return None;
    };
    let float = is_number(text)
        .then(|| text.parse::<f64>().ok())
        .flatten()?;
    if !float.is_finite() {
        return None;
    }
    let integer = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'-');
    let value = integer
        .then(|| text.parse::<i64>().ok())
        .flatten()
        .map_or(SqlValue::Double(float), SqlValue::Integer);
    Some((value, float))
}

/// Whether `text` is `-?digits(.digits)?([eE][+-]?digits)?`.
fn is_number(text: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let text = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(mantissa),
    };
    let exponent_ok = exponent
        .is_none_or(|exponent| digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)));
    mantissa_ok && exponent_ok
}

/// A percentage from 0, written with or without `%`.
fn percent(value: &Value) -> Result<f64, Wrong> {
    let number = match value {
        Value::Percent(text) => number(&Value::Number(text.clone())),
        other => number(other),
    };
    number
        .map(|(_, value)| value)
        .filter(|value| *value >= 0.0)
        .ok_or_else(|| "`max` is not a number from 0".to_owned())
}

/// A duration of MG-REQ-0366.5: a positive integer followed by `m`, `h` or `d`, in minutes.
fn duration(value: &Value) -> Result<i64, Wrong> {
    let wrong = || "`max` is not a duration such as `6h`".to_owned();
    let Value::Number(text) = value else {
        return Err(wrong());
    };
    let (count, unit) = text.split_at(text.len().checked_sub(1).ok_or_else(wrong)?);
    let minutes = match unit {
        "m" => 1,
        "h" => 60,
        "d" => 1_440,
        _ => return Err(wrong()),
    };
    let valid =
        !count.starts_with('0') && !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit());
    count
        .parse::<i64>()
        .ok()
        .filter(|_| valid)
        .and_then(|count| count.checked_mul(minutes))
        .ok_or_else(wrong)
}
