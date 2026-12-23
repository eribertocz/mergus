//! The one table of DuckDB's types (MG-REQ-0604): how a run carries a column of each from a
//! step to the ones that read it, to a preview and to gold. The planner, the engines and the
//! messages read it, so that no two of them disagree.

use arrow::datatypes::{DataType, TimeUnit};

use crate::quote::quote_identifier;

/// The widest precision of a `DECIMAL`.
const MAX_DECIMAL_DIGITS: u8 = 38;

/// The time zone of every session, in which DuckDB gives an instant (MG-REQ-0605).
const UTC: &str = "UTC";

/// How a run carries a column (MG-REQ-0604).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Carried {
    /// As it is, in this Arrow type (MG-REQ-0604.1).
    Same(DataType),
    /// As a column of this other DuckDB type, which holds the same values (MG-REQ-0604.2).
    As(&'static str),
    /// Not at all: the change that solves it is [`change`] (MG-REQ-0604.3).
    Refused,
}

/// The scalar types, as `DESCRIBE` writes them, but for `DECIMAL(<p>,<s>)` and `ENUM(...)`.
/// A type DuckDB lists that is not here is refused, and a test names it.
fn scalar(name: &str) -> Option<Carried> {
    use Carried::{As, Refused, Same};
    let naive = |unit| Same(DataType::Timestamp(unit, None));
    let zoned = |unit| Same(DataType::Timestamp(unit, Some(UTC.into())));
    Some(match name {
        "BOOLEAN" => Same(DataType::Boolean),
        "TINYINT" => Same(DataType::Int8),
        "SMALLINT" => Same(DataType::Int16),
        "INTEGER" => Same(DataType::Int32),
        "BIGINT" => Same(DataType::Int64),
        "UTINYINT" => Same(DataType::UInt8),
        "USMALLINT" => Same(DataType::UInt16),
        "UINTEGER" => Same(DataType::UInt32),
        "UBIGINT" => Same(DataType::UInt64),
        "FLOAT" => Same(DataType::Float32),
        "DOUBLE" => Same(DataType::Float64),
        "VARCHAR" => Same(DataType::Utf8),
        "BLOB" => Same(DataType::Binary),
        "DATE" => Same(DataType::Date32),
        "TIME" => Same(DataType::Time64(TimeUnit::Microsecond)),
        "TIMESTAMP" => naive(TimeUnit::Microsecond),
        "TIMESTAMP_S" => naive(TimeUnit::Second),
        "TIMESTAMP_MS" => naive(TimeUnit::Millisecond),
        "TIMESTAMP_NS" => naive(TimeUnit::Nanosecond),
        "TIMESTAMP WITH TIME ZONE" => zoned(TimeUnit::Microsecond),
        "TIMESTAMPTZ_NS" => zoned(TimeUnit::Nanosecond),
        // `sum` of an integer gives the first.
        "HUGEINT" | "UHUGEINT" => As("DECIMAL(38,0)"),
        "UUID" | "JSON" => As("VARCHAR"),
        // An untyped `NULL`, in quotes in a description.
        "\"NULL\"" => As("INTEGER"),
        "BIT"
        | "BIGNUM"
        | "GEOMETRY"
        | "INTERVAL"
        | "PARQUET_VARIANT"
        | "TIME WITH TIME ZONE"
        | "TIME_NS"
        | "TYPE"
        | "VARIANT" => Refused,
        _ => return None,
    })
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

/// How a run carries a column of `data_type`, a type as `DESCRIBE` writes it. A type DuckDB
/// does not have yet is refused.
#[must_use]
pub fn carried(data_type: &str) -> Carried {
    if let Some(data_type) = decimal(data_type) {
        return Carried::Same(data_type);
    }
    if arguments(data_type, "ENUM").is_some() {
        return Carried::As("VARCHAR");
    }
    scalar(data_type).unwrap_or(Carried::Refused)
}

/// The DuckDB type a run holds a column of `data_type` in, and its Arrow type; `None` when no
/// run carries it.
#[must_use]
pub fn held(data_type: &str) -> Option<(&str, DataType)> {
    match carried(data_type) {
        Carried::Same(arrow) => Some((data_type, arrow)),
        Carried::As(other) => match carried(other) {
            Carried::Same(arrow) => Some((other, arrow)),
            _ => None,
        },
        Carried::Refused => None,
    }
}

/// The DuckDB type that holds every value of the Arrow type `data_type` exactly, `None` when
/// there is none. An instant is held without the zone it is shown in.
#[must_use]
pub fn duckdb_type(data_type: &DataType) -> Option<String> {
    const NAMES: [&str; 21] = [
        "BOOLEAN",
        "TINYINT",
        "SMALLINT",
        "INTEGER",
        "BIGINT",
        "UTINYINT",
        "USMALLINT",
        "UINTEGER",
        "UBIGINT",
        "FLOAT",
        "DOUBLE",
        "VARCHAR",
        "BLOB",
        "DATE",
        "TIME",
        "TIMESTAMP",
        "TIMESTAMP_S",
        "TIMESTAMP_MS",
        "TIMESTAMP_NS",
        "TIMESTAMP WITH TIME ZONE",
        "TIMESTAMPTZ_NS",
    ];
    let plain = match data_type {
        DataType::LargeUtf8 | DataType::Utf8View => DataType::Utf8,
        DataType::LargeBinary | DataType::BinaryView => DataType::Binary,
        DataType::Timestamp(unit, Some(_)) => DataType::Timestamp(*unit, Some(UTC.into())),
        DataType::Decimal128(precision, scale) => {
            let name = format!("DECIMAL({precision},{scale})");
            return decimal(&name).map(|_| name);
        }
        other => other.clone(),
    };
    let same = Some(Carried::Same(plain));
    let name = NAMES.into_iter().find(|name| scalar(name) == same)?;
    Some(name.to_owned())
}

/// The change that carries the column `column` of `data_type`, a type no run carries
/// (MG-REQ-0604.3): what the last step of the model writes instead of the column.
#[must_use]
pub fn change(column: &str, data_type: &str) -> String {
    let plain = |text: &str| {
        let mut bytes = text.bytes();
        let first = bytes
            .next()
            .is_some_and(|it| it.is_ascii_lowercase() || it == b'_');
        first && bytes.all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || it == b'_')
    };
    let column = match plain(column) {
        true => column.to_owned(),
        false => quote_identifier(column),
    };
    let nested = ["STRUCT(", "TUPLE(", "MAP(", "UNION("];
    if data_type.ends_with(']') {
        format!(
            "`to_json({column}) AS {column}` to keep it whole, as text, or \
             `unnest({column}) AS {column}` for one row per element"
        )
    } else if data_type.ends_with("VARIANT")
        || nested.iter().any(|head| data_type.starts_with(head))
    {
        format!("`to_json({column}) AS {column}` to keep it whole, as text")
    } else {
        format!("`CAST({column} AS VARCHAR) AS {column}` to keep it as text")
    }
}

/// The types of the elements of a list or an array, of the members of a struct, a tuple or a
/// union, or of the keys and the values of a map; `None` for another type.
#[must_use]
pub fn members(data_type: &str) -> Option<Vec<&str>> {
    let text = data_type.trim();
    if let Some(element) = element(text) {
        return Some(vec![element]);
    }
    let named = |head| {
        let arguments = arguments(text, head)?;
        split(arguments).into_iter().map(member).collect()
    };
    arguments(text, "TUPLE")
        .or_else(|| arguments(text, "MAP"))
        .map(split)
        .or_else(|| named("STRUCT"))
        .or_else(|| named("UNION"))
}

/// The type of the elements of `<type>[]` or `<type>[<n>]`.
fn element(text: &str) -> Option<&str> {
    let (element, size) = text.strip_suffix(']')?.rsplit_once('[')?;
    size.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then_some(element)
}

/// The arguments of `text`, split at the commas outside parentheses and quotes, trimmed.
fn split(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quoted, mut start) = (0_usize, None, 0);
    for (at, character) in text.char_indices() {
        match (character, quoted) {
            ('"' | '\'', None) => quoted = Some(character),
            (_, Some(quote)) if character == quote => quoted = None,
            (_, Some(_)) => {}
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

/// The type of the member `<name> <type>`, its name bare or between double quotes, in which a
/// double quote is written twice.
fn member(text: &str) -> Option<&str> {
    let mut quoted = false;
    let (end, _) = text.char_indices().find(|(_, character)| {
        quoted ^= *character == '"';
        !quoted && character.is_whitespace()
    })?;
    let (name, data_type) = text.split_at_checked(end)?;
    let bare = |name: &str| {
        name.bytes()
            .all(|it| it.is_ascii_alphanumeric() || it == b'_')
    };
    (is_quoted(name, '"') || bare(name)).then(|| data_type.trim())
}

/// Whether `data_type` is a scalar type a column can be declared with: neither an untyped
/// `NULL`, nor the values of an `ENUM`.
pub(crate) fn is_scalar(data_type: &str) -> bool {
    decimal(data_type).is_some() || (scalar(data_type).is_some() && !is_quoted(data_type, '"'))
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
    decimal(data_type).is_some() || scalar(data_type).is_some()
}

#[cfg(test)]
mod tests;
