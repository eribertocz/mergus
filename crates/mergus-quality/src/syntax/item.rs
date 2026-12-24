//! Each test as one item of the tables of tests (MG-REQ-0806.5): the text a test is reported
//! with and enters a fingerprint with (MG-REQ-0806.8), whichever form writes it.

use mergus_contracts::time::Unit;
use mergus_ports::{PortError, SqlParser, SqlValue, quote_identifier};
use serde_json::Value;

use super::table::EXPECT;
use crate::{Action, Check, Test};

/// The seconds of a minute.
const MINUTE: i64 = 60;

/// One item of a table of tests.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    /// The key of the test: `not_null`, `expect` and so on.
    pub(crate) test: String,
    /// The column, for a test that holds its items by column.
    pub(crate) column: Option<String>,
    /// The value of the item.
    pub(crate) value: Value,
}

impl Item {
    /// The item of `value`, the table of one test alone; `None` for any other value.
    pub(crate) fn of_value(value: &Value) -> Option<Self> {
        let (test, value) = only(value)?;
        let by_column = matches!(test, "accepted_values" | "relationship" | "freshness");
        let (column, value) = if by_column {
            let (column, value) = only(value)?;
            (Some(column.to_owned()), value)
        } else {
            (None, value)
        };
        Some(Self {
            test: test.to_owned(),
            column,
            value: value.clone(),
        })
    }

    /// The TOML of the item alone, such as `unique = ["country", "day"]` or
    /// `freshness.sale_date = "6 hours"`.
    pub(crate) fn text(&self) -> String {
        let column = self.column.as_deref().map(key);
        let column = column.map_or_else(String::new, |column| format!(".{column}"));
        format!("{}{column} = {}", self.test, toml(&self.value))
    }
}

/// The one key of the table `value` and its value.
fn only(value: &Value) -> Option<(&str, &Value)> {
    let mut entries = value.as_object()?.iter();
    let (key, value) = entries.next()?;
    entries.next().is_none().then_some((key.as_str(), value))
}

/// The items `check` is, one per pattern of a `not_null` and one for any other test. A `range`
/// is the `expect` a NULL passes (MG-REQ-0806.4).
///
/// # Errors
///
/// Fails with the [`PortError`] of `parser`, which says whether a column needs quotes in SQL.
pub(crate) fn items(check: &Check, parser: &dyn SqlParser) -> Result<Vec<Item>, PortError> {
    let item = |test: &str, column: Option<&String>, value: Value| Item {
        test: test.to_owned(),
        column: column.cloned(),
        value,
    };
    Ok(vec![match &check.test {
        Test::NotNull { columns } => {
            let patterns = columns.iter().map(|column| Value::from(column.as_str()));
            return Ok(patterns
                .map(|value| item("not_null", None, value))
                .collect());
        }
        Test::Unique { columns } => {
            let value = match columns.as_slice() {
                [column] => Value::from(column.as_str()),
                columns => Value::from(columns),
            };
            item("unique", None, value)
        }
        Test::AcceptedValues { column, values } => {
            let values = values.iter().map(json).collect();
            item("accepted_values", Some(column), Value::Array(values))
        }
        Test::Range { column, min, max } => {
            let sql = range(&sql_name(column, parser)?, min.as_ref(), max.as_ref());
            item(EXPECT, None, Value::from(sql))
        }
        Test::Relationship {
            column,
            model,
            model_column,
        } => {
            let target = Value::from(format!("{model}.{model_column}"));
            item("relationship", Some(column), target)
        }
        Test::Expr { sql, .. } => item(EXPECT, None, Value::from(sql.as_str())),
        Test::RowCountChange { max_percent } => {
            item("row_count_change", None, percent(*max_percent))
        }
        Test::Freshness {
            column,
            max_minutes,
        } => item("freshness", Some(column), interval(*max_minutes)),
    }])
}

/// The texts of `checks` as a fingerprint takes them (MG-REQ-0806.8): each item once with its
/// action, sorted.
///
/// # Errors
///
/// Fails with the [`PortError`] of `parser`.
pub(crate) fn texts<'c>(
    checks: impl Iterator<Item = &'c Check>,
    parser: &dyn SqlParser,
) -> Result<Vec<String>, PortError> {
    let mut texts = Vec::new();
    for check in checks {
        let action = match check.action {
            Action::Block => "block",
            Action::Warn => "warn",
        };
        let items = items(check, parser)?;
        texts.extend(items.iter().map(|item| format!("{action} {}", item.text())));
    }
    texts.sort();
    texts.dedup();
    Ok(texts)
}

/// The condition of a `range`: a NULL passes it.
fn range(column: &str, min: Option<&SqlValue>, max: Option<&SqlValue>) -> String {
    let bounds = match (min, max) {
        (Some(min), Some(max)) => format!("BETWEEN {} AND {}", number(min), number(max)),
        (Some(min), None) => format!(">= {}", number(min)),
        (None, Some(max)) => format!("<= {}", number(max)),
        (None, None) => "IS NOT NULL".to_owned(),
    };
    format!("{column} IS NULL OR {column} {bounds}")
}

/// A bound as DuckDB reads it with the type the list form binds: a `DOUBLE` needs its
/// exponent, since DuckDB reads `0.5` as a `DECIMAL`.
fn number(value: &SqlValue) -> String {
    match value {
        SqlValue::Integer(value) => value.to_string(),
        SqlValue::Double(value) => {
            let text = format!("{value:?}");
            if text.contains('e') {
                text
            } else {
                format!("{text}e0")
            }
        }
        _ => "NULL".to_owned(),
    }
}

/// The column `name` in SQL: bare when DuckDB reads it as a column, else in quotes.
fn sql_name(name: &str, parser: &dyn SqlParser) -> Result<String, PortError> {
    let tree = parser.parse_select_list(name)?;
    let tree: Value = serde_json::from_str(&tree).unwrap_or_default();
    let column = tree.pointer("/statements/0/node/select_list/0");
    // Only a reference to a column has `column_names`.
    let read = column.and_then(|column| column.pointer("/column_names/0"));
    let bare = read.and_then(Value::as_str) == Some(name);
    Ok(if bare {
        name.to_owned()
    } else {
        quote_identifier(name).into()
    })
}

/// An accepted value as JSON.
fn json(value: &SqlValue) -> Value {
    match value {
        SqlValue::Text(text) => Value::from(text.as_str()),
        SqlValue::Integer(integer) => Value::from(*integer),
        SqlValue::Double(double) => Value::from(*double),
        SqlValue::Boolean(flag) => Value::from(*flag),
        _ => Value::Null,
    }
}

/// A percentage: an integer when it is one a `f64` holds exactly.
fn percent(value: f64) -> Value {
    let text = format!("{value}");
    text.parse::<i64>()
        .map_or_else(|_| Value::from(value), Value::from)
}

/// `minutes` as an interval text in the longest unit that divides them.
fn interval(minutes: i64) -> Value {
    let (count, name) = [(Unit::Day, "day"), (Unit::Hour, "hour")]
        .into_iter()
        .find_map(|(unit, name)| {
            let length = i64::try_from(unit.seconds()).ok()? / MINUTE;
            (minutes % length == 0).then_some((minutes / length, name))
        })
        .unwrap_or((minutes, "minute"));
    let plural = if count == 1 { "" } else { "s" };
    Value::from(format!("{count} {name}{plural}"))
}

/// The key `name` of a table: bare when TOML lets it be.
pub(crate) fn key(name: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if !name.is_empty() && name.chars().all(bare) {
        name.to_owned()
    } else {
        string(name)
    }
}

/// The TOML of `value`, on one line.
pub(crate) fn toml(value: &Value) -> String {
    match value {
        Value::String(text) => string(text),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(toml).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(table) => {
            let entries: Vec<String> = table
                .iter()
                .map(|(name, value)| format!("{} = {}", key(name), toml(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
        other => other.to_string(),
    }
}

/// `text` as a TOML basic string: the escapes of a JSON string, and that of DEL, which TOML
/// refuses bare.
fn string(text: &str) -> String {
    Value::from(text).to_string().replace('\u{7f}', "\\u007F")
}
