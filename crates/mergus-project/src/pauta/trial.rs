//! The `examples` of a model (`vendor/pauta/spec/1-core.md`): the rows that its code gets, those
//! that it has to give, and how both are compared.

use mergus_ports::{SqlText, quote_identifier, sql};
use serde_json::Value;

use super::literal::Literal;
use super::yaml::{Node, Written, quoted};
use super::{Column, DataType};

/// One test of the calculation of a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    /// Its name.
    pub name: String,
    /// The line it begins on, from 1.
    pub line: usize,
    /// The example, as written.
    node: Node,
}

/// A row of a result, as [`row_query`] gives it: the value of each column.
#[derive(Clone, Debug, PartialEq)]
pub struct Row(Vec<Value>);

/// What an example that is not met has of more and of less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Difference {
    /// The rows that were expected and did not come.
    pub missing: Vec<String>,
    /// The rows that came and were not expected.
    pub extra: Vec<String>,
}

impl Example {
    /// The example that `node` writes.
    pub(super) fn of(node: &Node) -> Option<Self> {
        Some(Self {
            name: node.get("name")?.text()?.to_owned(),
            line: node.line,
            node: node.clone(),
        })
    }

    /// The query of the rows that the input `local`, of a table with `columns`, has: none when the
    /// example does not name it.
    #[must_use]
    pub fn given(&self, local: &str, columns: &[Column]) -> Literal {
        let given = self.node.get("given").and_then(|given| given.get(local));
        rows(given, columns.iter())
    }

    /// The query of the rows that must come out, with the columns `columns` that the code gives.
    #[must_use]
    pub fn expected<'c>(&self, columns: impl Iterator<Item = &'c Column> + Clone) -> Literal {
        rows(self.node.get("expect"), columns)
    }
}

/// The query of the rows that `node` writes, with `columns`: one that is not written is empty.
fn rows<'c>(node: Option<&Node>, columns: impl Iterator<Item = &'c Column> + Clone) -> Literal {
    let empty = Node {
        line: 0,
        written: Written::Null,
    };
    let row = |row: &Node| {
        let values = columns.clone().map(|column| {
            let value = row.get(&column.name).unwrap_or(&empty);
            column.data_type.literal(value)
        });
        let names: Vec<SqlText> = columns
            .clone()
            .map(|column| quote_identifier(&column.name))
            .collect();
        Literal::listed(values, |at, value| {
            sql!("{value} AS {name}", value, name = names[at].clone())
        })
    };
    let written = node.map(Node::items).unwrap_or_default();
    if written.is_empty() {
        let none = row(&empty);
        let columns = none.sql;
        let sql = sql!("SELECT {columns} WHERE false", columns);
        return Literal { sql, ..none };
    }
    let mut values = Vec::new();
    let selects = written.iter().map(|it| {
        let row = row(it);
        values.extend(row.values);
        sql!("SELECT {columns}", columns = row.sql)
    });
    let sql = SqlText::join(selects.collect::<Vec<_>>(), &sql!("\nUNION ALL "));
    Literal { sql, values }
}

/// The query of the rows of `table`, which has `columns`, each as one text that [`Row::read`] reads.
#[must_use]
pub fn row_query<'c>(columns: impl Iterator<Item = &'c Column>, table: &SqlText) -> SqlText {
    let values = columns.enumerate().map(|(at, column)| {
        let name = quote_identifier(&at.to_string());
        let value = text_of(&column.data_type, quote_identifier(&column.name));
        sql!("{name} := {value}", name, value)
    });
    let values = SqlText::join(values.collect::<Vec<_>>(), &sql!(", "));
    sql!(
        "SELECT CAST(to_json(struct_pack({values})) AS VARCHAR) AS given FROM {table}",
        values,
        table
    )
}

/// The value `value` of `data_type`, with every scalar in it as text: a number keeps its digits, and
/// an instant is in UTC.
fn text_of(data_type: &DataType, value: SqlText) -> SqlText {
    // The name of a list inside another hides the one around it, which its rows do not need.
    let item = quote_identifier("item");
    match data_type {
        DataType::List(inner) => {
            let inner = text_of(inner, item.clone());
            sql!(
                "list_transform({value}, lambda {item}: {inner})",
                value,
                item,
                inner
            )
        }
        DataType::Map(key, held) => {
            let key = text_of(key, sql!("{item}.key", item));
            let held = text_of(held, sql!("{item}.value", item));
            sql!(
                "list_transform(map_entries({value}), lambda {item}: \
                 struct_pack(key := {key}, value := {held}))",
                value,
                item,
                key,
                held
            )
        }
        DataType::Struct(fields) => {
            let fields = fields.iter().map(|(name, field)| {
                let name = quote_identifier(name);
                let held = text_of(field, sql!("({value}).{name}", value, name));
                sql!("{name} := {held}", name, held)
            });
            let fields = SqlText::join(fields.collect::<Vec<_>>(), &sql!(", "));
            sql!(
                "CASE WHEN {value} IS NOT NULL THEN struct_pack({fields}) END",
                value,
                fields
            )
        }
        DataType::Binary => sql!("lower(hex({value}))", value),
        DataType::TimestampTz => sql!(
            "CASE WHEN isfinite({value}) \
             THEN strftime(make_timestamp(epoch_us({value})), '%Y-%m-%dT%H:%M:%S.%fZ') \
             ELSE CAST({value} AS VARCHAR) END",
            value
        ),
        DataType::Timestamp => sql!("replace(CAST({value} AS VARCHAR), ' ', 'T')", value),
        _ => sql!("CAST({value} AS VARCHAR)", value),
    }
}

impl Row {
    /// The row that `text`, one of [`row_query`], is.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let Ok(Value::Object(mut row)) = serde_json::from_str(text) else {
            return None;
        };
        let values = (0..row.len()).map(|at| row.remove(&at.to_string()));
        values.collect::<Option<_>>().map(Self)
    }

    /// Whether the values of both rows are the same, those of a column of its type in `columns`.
    fn is(&self, other: &Self, columns: &[&Column]) -> bool {
        let mut pairs = columns.iter().zip(self.0.iter().zip(&other.0));
        pairs.all(|(column, (one, two))| column.data_type.same(one, two))
    }

    /// The row as an example writes it, with `columns`; an empty value is left out.
    fn shown(&self, columns: &[&Column]) -> String {
        let pairs = columns.iter().zip(&self.0);
        let pairs = pairs.filter(|(_, value)| !value.is_null());
        let pairs = pairs.map(|(column, value)| {
            let value = column.data_type.shown(value);
            format!("{}: {value}", quoted(&column.name))
        });
        format!("{{{}}}", pairs.collect::<Vec<_>>().join(", "))
    }
}

/// How the rows `given` differ from those `expected`, both of `columns`: as sets that count the
/// repeated ones, whatever their order.
#[must_use]
pub fn difference<'c>(
    columns: impl Iterator<Item = &'c Column>,
    expected: &[Row],
    given: &[Row],
) -> Difference {
    let columns: Vec<&Column> = columns.collect();
    let mut taken: Vec<Option<usize>> = vec![None; given.len()];
    let missing = (0..expected.len()).filter(|&at| {
        let same = |row: usize, other: usize| expected[row].is(&given[other], &columns);
        !pair(at, &same, &mut taken, &mut vec![false; given.len()])
    });
    let missing: Vec<String> = missing.map(|at| expected[at].shown(&columns)).collect();
    let extra = given.iter().zip(&taken).filter(|(_, by)| by.is_none());
    Difference {
        missing,
        extra: extra.map(|(row, _)| row.shown(&columns)).collect(),
    }
}

/// Gives the row `at` one of those of `taken` that is the `same` and that nobody has, or whose
/// owner can have another one: two numbers that are almost equal are the same, so the first that
/// fits is not always the one to take. Each of them is `tried` once.
fn pair(
    at: usize,
    same: &impl Fn(usize, usize) -> bool,
    taken: &mut [Option<usize>],
    tried: &mut [bool],
) -> bool {
    for other in 0..taken.len() {
        if tried[other] || !same(at, other) {
            continue;
        }
        tried[other] = true;
        let is_free = match taken[other] {
            None => true,
            Some(owner) => pair(owner, same, taken, tried),
        };
        if is_free {
            taken[other] = Some(at);
            return true;
        }
    }
    false
}

impl DataType {
    /// Whether `one` and `two`, values of this type as [`row_query`] gives them, are the same.
    fn same(&self, one: &Value, two: &Value) -> bool {
        let empty = self.is_empty(one);
        if empty || self.is_empty(two) {
            return empty && self.is_empty(two);
        }
        match (self, one, two) {
            (Self::Float(bits), Value::String(one), Value::String(two)) => {
                near(one, two, *bits).unwrap_or(one == two)
            }
            (Self::Json, Value::String(one), Value::String(two)) => {
                let read = |text: &str| serde_json::from_str::<Value>(text).ok();
                read(one)
                    .zip(read(two))
                    .is_some_and(|(one, two)| same_json(&one, &two))
            }
            (Self::List(item), Value::Array(one), Value::Array(two)) => {
                one.len() == two.len() && one.iter().zip(two).all(|(a, b)| item.same(a, b))
            }
            (Self::Struct(fields), one, two) => fields
                .iter()
                .all(|(name, field)| field.same(&one[name], &two[name])),
            (Self::Map(key, held), Value::Array(one), Value::Array(two)) => {
                let is = |a: &Value, b: &Value| {
                    key.same(&a["key"], &b["key"]) && held.same(&a["value"], &b["value"])
                };
                one.len() == two.len() && one.iter().all(|a| two.iter().any(|b| is(a, b)))
            }
            _ => one == two,
        }
    }

    /// Whether `value` is empty, as the `null` of a `json` is.
    fn is_empty(&self, value: &Value) -> bool {
        value.is_null() || *self == Self::Json && value == "null"
    }

    /// `value` as an example writes it.
    fn shown(&self, value: &Value) -> String {
        match (self, value) {
            (_, Value::Null) => "null".to_owned(),
            (Self::List(item), Value::Array(items)) => {
                let items = items.iter().map(|value| item.shown(value));
                format!("[{}]", items.collect::<Vec<_>>().join(", "))
            }
            (Self::Struct(fields), _) => {
                let fields = fields.iter().map(|(name, field)| {
                    format!("{}: {}", quoted(name), field.shown(&value[name]))
                });
                format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
            }
            (Self::Map(key, held), Value::Array(entries)) => {
                let entries = entries.iter().map(|entry| {
                    let key = match &entry["key"] {
                        Value::String(text) => Value::from(text.as_str()).to_string(),
                        other => key.shown(other),
                    };
                    format!("{key}: {}", held.shown(&entry["value"]))
                });
                format!("{{{}}}", entries.collect::<Vec<_>>().join(", "))
            }
            (Self::Boolean | Self::Integer(_) | Self::Decimal(..) | Self::Json, _) => {
                value.as_str().unwrap_or_default().to_owned()
            }
            (Self::Float(_), Value::String(text)) => match text.as_str() {
                "nan" => "\"NaN\"".to_owned(),
                "inf" => "\"Infinity\"".to_owned(),
                "-inf" => "\"-Infinity\"".to_owned(),
                number => number.to_owned(),
            },
            (_, Value::String(text)) => quoted(text),
            (_, other) => other.to_string(),
        }
    }
}

/// Whether two values of JSON are the same, whatever the order of their keys and the form of their
/// numbers.
fn same_json(one: &Value, two: &Value) -> bool {
    match (one, two) {
        (Value::Number(a), Value::Number(b)) => a == b || a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_json(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            let same = |(key, a): (&String, &Value)| b.get(key).is_some_and(|b| same_json(a, b));
            a.len() == b.len() && a.iter().all(same)
        }
        _ => one == two,
    }
}

/// Whether the numbers `one` and `two` of `bits` bits are equal: at most 10⁻⁹ times the larger of
/// both apart, or 10⁻⁶ times those of 32 bits. `None` when one is no number.
fn near(one: &str, two: &str, bits: u8) -> Option<bool> {
    let (one, two): (f64, f64) = (one.parse().ok()?, two.parse().ok()?);
    let most = if bits == 32 { 1e-6 } else { 1e-9 };
    let equal = one == two || one.is_nan() && two.is_nan();
    let finite = one.is_finite() && two.is_finite();
    Some(equal || finite && (one - two).abs() <= most * one.abs().max(two.abs()))
}
