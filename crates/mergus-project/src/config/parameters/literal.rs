//! The type and the value of the literal of a parameter (MG-REQ-0693).

use mergus_contracts::time::days_from_civil;
use mergus_contracts::{Text, text};
use mergus_ports::SqlValue;
use serde_json::{Number, Value};
use toml::de::DeValue;
use toml::value::{Datetime, Offset};

use super::{Parameter, ParameterOrigin, ParameterType, ScalarType};
use crate::config::convert::rfc3339;
use crate::config::reference::SecretForm;
use crate::config::secret::is_literal_secret;

/// The parameter whose value is the literal `value`, or why it cannot be one
/// (MG-REQ-0693.1).
pub(super) fn parameter(value: &DeValue<'_>, origin: ParameterOrigin) -> Result<Parameter, Text> {
    let DeValue::Array(items) = value else {
        let (scalar, json, sql) = literal(value)?;
        return Ok(Parameter {
            data_type: ParameterType::of(scalar),
            json,
            sql,
            origin,
        });
    };
    let mut of = None;
    let (mut json, mut sql) = (Vec::new(), Vec::new());
    for item in items {
        let (scalar, item, bound) = literal(item.get_ref())?;
        let first = *of.get_or_insert(scalar);
        if first != scalar {
            let (first, other) = (
                ParameterType::of(first).to_string(),
                ParameterType::of(scalar).to_string(),
            );
            return Err(text!("project-array-types", first, other));
        }
        json.push(item);
        sql.push(bound);
    }
    let scalar = of.ok_or(text!("project-array-empty"))?;
    Ok(Parameter {
        data_type: ParameterType { scalar, list: true },
        json: Value::Array(json),
        sql: SqlValue::List(sql),
        origin,
    })
}

/// The type and the value of a literal that is not an array.
fn literal(value: &DeValue<'_>) -> Result<(ScalarType, Value, SqlValue), Text> {
    Ok(match value {
        DeValue::String(text) => {
            let json = Value::from(text.as_ref());
            if SecretForm::of_value(&json).is_some() {
                return Err(text!("project-secret-parameter"));
            }
            (ScalarType::Text, json, SqlValue::Text(text.to_string()))
        }
        DeValue::Integer(integer) => {
            let integer = i64::from_str_radix(integer.as_str(), integer.radix())
                .map_err(|_| text!("project-integer-out-of-range"))?;
            let sql = SqlValue::Integer(integer);
            (ScalarType::Integer, Value::from(integer), sql)
        }
        DeValue::Float(float) => {
            let number = float.as_str().parse::<f64>().ok();
            let number = number.and_then(|value| Some((Number::from_f64(value)?, value)));
            let (json, value) = number.ok_or(text!("project-nan"))?;
            let sql = SqlValue::Double(value);
            (ScalarType::Float, Value::Number(json), sql)
        }
        DeValue::Boolean(flag) => {
            let sql = SqlValue::Boolean(*flag);
            (ScalarType::Boolean, Value::Bool(*flag), sql)
        }
        DeValue::Datetime(datetime) => {
            let (scalar, sql) = moment(datetime)?;
            (scalar, Value::from(rfc3339(datetime)), sql)
        }
        DeValue::Array(_) => {
            return Err(text!("project-array-nested"));
        }
        DeValue::Table(table) => {
            let named = |key: &str| table.len() == 1 && table.get(key).is_some();
            return Err(if named("secret") || named("file") {
                text!("project-secret-parameter")
            } else {
                text!("project-parameter-table")
            });
        }
    })
}

/// The type and the value of a date or a time, whose fraction DuckDB and Python hold to the
/// microsecond. A leap second is the next one, as DuckDB counts it.
fn moment(datetime: &Datetime) -> Result<(ScalarType, SqlValue), Text> {
    let date = datetime.date.ok_or(text!("project-local-time"))?;
    let days = days_from_civil(date.year.into(), date.month.into(), date.day.into());
    let Some(time) = datetime.time else {
        let days = i32::try_from(days).map_err(|_| text!("project-date-out-of-range"))?;
        return Ok((ScalarType::Date, SqlValue::Date(days)));
    };
    let minutes = days * 1_440 + i64::from(time.hour) * 60 + i64::from(time.minute);
    let micros = |minutes: i64| {
        (minutes * 60 + i64::from(time.second)) * 1_000_000 + i64::from(time.nanosecond / 1_000)
    };
    Ok(match datetime.offset {
        None => (ScalarType::Timestamp, SqlValue::Timestamp(micros(minutes))),
        Some(offset) => {
            let ahead = match offset {
                Offset::Z => 0,
                Offset::Custom { minutes } => i64::from(minutes),
            };
            let utc = micros(minutes - ahead);
            (ScalarType::TimestampTz, SqlValue::TimestampTz(utc))
        }
    })
}

/// Whether the value `json` of the parameter `name`, or an item of it, is a literal secret
/// (MG-REQ-0320).
pub(super) fn holds_secret(name: &str, json: &Value) -> bool {
    match json {
        Value::Array(items) => items.iter().any(|item| holds_secret(name, item)),
        Value::String(text) => is_literal_secret(Some(name), text),
        _ => false,
    }
}
