//! The one table of DuckDB's types (MG-REQ-0604): the Arrow type each one crosses a boundary in,
//! from a step to the ones that read it, to a preview and to gold, and the way back. The planner,
//! the engines and the adapters read it, so that no two of them disagree.

use std::collections::HashMap;
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Fields, TimeUnit};

use crate::quote::quote_identifier;
use crate::{SqlText, sql};

/// The widest precision of a `DECIMAL`.
const MAX_DECIMAL_DIGITS: u8 = 38;

/// The time zone of every session, in which DuckDB gives an instant (MG-REQ-0605).
const UTC: &str = "UTC";

/// The key of the metadata of a field of text that DuckDB holds as another type.
const HELD_AS: &str = "mergus.type";

/// The types that Arrow has as text: [`HELD_AS`] tells them from a `VARCHAR`.
const TEXTS: [&str; 2] = ["UUID", "JSON"];

/// The scalar types without an Arrow type, as `DESCRIBE` writes them, but for `ENUM(...)`. An
/// untyped `NULL` is written in quotes.
const NOT_CARRIED: [&str; 12] = [
    "HUGEINT",
    "UHUGEINT",
    "BIT",
    "BIGNUM",
    "GEOMETRY",
    "INTERVAL",
    "PARQUET_VARIANT",
    "TIME WITH TIME ZONE",
    "TIME_NS",
    "TYPE",
    "VARIANT",
    "\"NULL\"",
];

/// The scalar types that cross a boundary as they are, but for `DECIMAL(<p>,<s>)` and [`TEXTS`],
/// as `DESCRIBE` writes them.
const SCALARS: [(&str, DataType); 19] = [
    ("BOOLEAN", DataType::Boolean),
    ("TINYINT", DataType::Int8),
    ("SMALLINT", DataType::Int16),
    ("INTEGER", DataType::Int32),
    ("BIGINT", DataType::Int64),
    ("UTINYINT", DataType::UInt8),
    ("USMALLINT", DataType::UInt16),
    ("UINTEGER", DataType::UInt32),
    ("UBIGINT", DataType::UInt64),
    ("FLOAT", DataType::Float32),
    ("DOUBLE", DataType::Float64),
    ("VARCHAR", DataType::Utf8),
    ("BLOB", DataType::Binary),
    ("DATE", DataType::Date32),
    ("TIME", DataType::Time64(TimeUnit::Microsecond)),
    (
        "TIMESTAMP",
        DataType::Timestamp(TimeUnit::Microsecond, None),
    ),
    ("TIMESTAMP_S", DataType::Timestamp(TimeUnit::Second, None)),
    (
        "TIMESTAMP_MS",
        DataType::Timestamp(TimeUnit::Millisecond, None),
    ),
    (
        "TIMESTAMP_NS",
        DataType::Timestamp(TimeUnit::Nanosecond, None),
    ),
];

/// The types of an instant, by the unit it is counted in.
const INSTANTS: [(&str, TimeUnit); 2] = [
    ("TIMESTAMP WITH TIME ZONE", TimeUnit::Microsecond),
    ("TIMESTAMPTZ_NS", TimeUnit::Nanosecond),
];

/// The Arrow type of the scalar type `name`, `None` for another type.
fn scalar(name: &str) -> Option<DataType> {
    let plain = SCALARS.iter().find(|(scalar, _)| *scalar == name);
    let instant = INSTANTS.iter().find(|(instant, _)| *instant == name);
    plain
        .map(|(_, data_type)| data_type.clone())
        .or_else(|| instant.map(|(_, unit)| DataType::Timestamp(*unit, Some(UTC.into()))))
        .or_else(|| decimal(name))
}

/// The Arrow type of `DECIMAL(<p>,<s>)`, `None` for another type.
fn decimal(data_type: &str) -> Option<DataType> {
    let (precision, scale) = arguments(data_type, "DECIMAL")?.split_once(',')?;
    let digits = |part: &str| {
        let part = part.trim();
        let plain = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        plain.then(|| part.parse::<u8>().ok()).flatten()
    };
    let (precision, scale) = (digits(precision)?, digits(scale)?);
    ((1..=MAX_DECIMAL_DIGITS).contains(&precision) && scale <= precision)
        .then(|| DataType::Decimal128(precision, scale.cast_signed()))
}

/// The text between the parentheses of `<head>(...)`, `None` for another type.
fn arguments<'t>(data_type: &'t str, head: &str) -> Option<&'t str> {
    data_type
        .strip_prefix(head)?
        .strip_prefix('(')?
        .strip_suffix(')')
}

/// The Arrow field that carries the column `name` of `data_type`, a type as `DESCRIBE` writes it;
/// `None` for a type no boundary carries. Every field but the key of a map can be empty.
#[must_use]
pub fn field(name: &str, data_type: &str) -> Option<Field> {
    let data_type = data_type.trim();
    if TEXTS.contains(&data_type) {
        let held = HashMap::from([(HELD_AS.to_owned(), data_type.to_owned())]);
        return Some(Field::new(name, DataType::Utf8, true).with_metadata(held));
    }
    let nested = || {
        if let Some((element, "")) = element(data_type) {
            return Some(DataType::List(Arc::new(field("item", element)?)));
        }
        if let Some(fields) = arguments(data_type, "STRUCT") {
            let fields = split(fields).into_iter().map(|text| {
                let (name, data_type) = member(text)?;
                field(&name, data_type)
            });
            return Some(DataType::Struct(fields.collect::<Option<Fields>>()?));
        }
        let [key, value] = split(arguments(data_type, "MAP")?)[..] else {
            return None;
        };
        let pair = vec![
            field("key", key)?.with_nullable(false),
            field("value", value)?,
        ];
        let entries = Field::new("entries", DataType::Struct(pair.into()), false);
        Some(DataType::Map(Arc::new(entries), false))
    };
    let data_type = scalar(data_type).or_else(nested)?;
    Some(Field::new(name, data_type, true))
}

/// The DuckDB type that holds every value of the Arrow field `field` exactly, as `DESCRIBE`
/// writes it; `None` when there is none. An instant is held without the zone it is shown in.
#[must_use]
pub fn duckdb_type(field: &Field) -> Option<SqlText> {
    if let Some(name) = field.metadata().get(HELD_AS) {
        return SqlText::column_type(name);
    }
    let named = |data_type: DataType| {
        let found = SCALARS.iter().find(|(_, scalar)| *scalar == data_type);
        SqlText::column_type(found?.0)
    };
    match field.data_type() {
        DataType::LargeUtf8 | DataType::Utf8View => named(DataType::Utf8),
        DataType::LargeBinary | DataType::BinaryView => named(DataType::Binary),
        DataType::Timestamp(unit, Some(_)) => {
            let found = INSTANTS.iter().find(|(_, instant)| instant == unit);
            SqlText::column_type(found?.0)
        }
        DataType::Decimal128(precision, scale) => {
            SqlText::column_type(&format!("DECIMAL({precision},{scale})"))
        }
        DataType::List(element) | DataType::LargeList(element) => {
            Some(sql!("{element}[]", element = duckdb_type(element)?))
        }
        DataType::Struct(fields) => {
            let fields = fields.iter().map(|field| {
                let name = quote_identifier(field.name());
                Some(sql!("{name} {held}", name, held = duckdb_type(field)?))
            });
            let fields = fields.collect::<Option<Vec<_>>>()?;
            let fields = SqlText::join(fields, &sql!(", "));
            Some(sql!("STRUCT({fields})", fields))
        }
        DataType::Map(entries, _) => {
            let DataType::Struct(pair) = entries.data_type() else {
                return None;
            };
            let [key, value] = &pair[..] else {
                return None;
            };
            let (key, value) = (duckdb_type(key)?, duckdb_type(value)?);
            Some(sql!("MAP({key}, {value})", key, value))
        }
        other => named(other.clone()),
    }
}

/// The types of the elements of a list or an array, of the members of a struct, a tuple or a
/// union, or of the keys and the values of a map; `None` for another type.
fn members(data_type: &str) -> Option<Vec<&str>> {
    let text = data_type.trim();
    if let Some((element, _)) = element(text) {
        return Some(vec![element]);
    }
    let named = |head| {
        let arguments = arguments(text, head)?;
        let members = split(arguments).into_iter().map(member);
        members.map(|member| Some(member?.1)).collect()
    };
    arguments(text, "TUPLE")
        .or_else(|| arguments(text, "MAP"))
        .map(split)
        .or_else(|| named("STRUCT"))
        .or_else(|| named("UNION"))
}

/// The type of the elements of `<type>[]` or `<type>[<n>]`, and `<n>`.
fn element(text: &str) -> Option<(&str, &str)> {
    let (element, size) = text.strip_suffix(']')?.rsplit_once('[')?;
    size.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then_some((element, size))
}

/// The arguments of `text`, split at the commas outside parentheses and quotes, trimmed.
fn split(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quoted, mut start) = (0_usize, None, 0);
    for (at, character) in text.char_indices() {
        match (character, quoted) {
            ('"' | '\'', None) => quoted = Some(character),
            (_, Some(quote)) if character == quote => quoted = None,
            ('(', None) => depth += 1,
            (')', None) => depth = depth.saturating_sub(1),
            (',', None) if depth == 0 => {
                parts.push(text.get(start..at).unwrap_or("").trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text.get(start..).unwrap_or("").trim());
    parts
}

/// The name and the type of the member `<name> <type>`, its name bare or between double quotes, in
/// which a double quote is written twice.
fn member(text: &str) -> Option<(String, &str)> {
    let mut quoted = false;
    let (end, _) = text.char_indices().find(|(_, character)| {
        quoted ^= *character == '"';
        !quoted && character.is_whitespace()
    })?;
    let (name, data_type) = text.split_at_checked(end)?;
    let bare = name
        .chars()
        .all(|it| it.is_alphanumeric() || it == '_' || !it.is_ascii());
    let name = if is_quoted(name, '"') {
        name.get(1..name.len() - 1)?.replace("\"\"", "\"")
    } else {
        bare.then(|| name.to_owned())?
    };
    Some((name, data_type.trim()))
}

/// Whether `data_type` is a scalar type a column can be declared with: neither an untyped
/// `NULL`, nor the values of an `ENUM`.
pub(crate) fn is_scalar(data_type: &str) -> bool {
    is_known(data_type) && !is_quoted(data_type, '"')
}

/// Whether `data_type` is a scalar type DuckDB describes, but for an `ENUM`.
fn is_known(data_type: &str) -> bool {
    scalar(data_type).is_some() || TEXTS.contains(&data_type) || NOT_CARRIED.contains(&data_type)
}

/// Whether `text` is one text between two `quote`, in which a quote is written twice.
fn is_quoted(text: &str, quote: char) -> bool {
    let inner = text
        .strip_prefix(quote)
        .and_then(|rest| rest.strip_suffix(quote));
    inner.is_some_and(|inner| {
        !inner
            .replace(&format!("{quote}{quote}"), "")
            .contains(quote)
    })
}

/// Whether `data_type` is a type DuckDB describes, scalar or nested, so that it can be written
/// in a statement: never other text.
#[must_use]
pub(crate) fn is_type(data_type: &str) -> bool {
    if let Some(members) = members(data_type) {
        return members.into_iter().all(is_type);
    }
    if let Some(values) = arguments(data_type, "ENUM") {
        return split(values).iter().all(|value| is_quoted(value, '\''));
    }
    is_known(data_type)
}

#[cfg(test)]
mod tests;
