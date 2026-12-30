// size: the types, what fits in each and the values it has, with their tests
//! The types of Pauta (`vendor/pauta/spec/types.md`), what fits in each one, and the values that
//! a declaration writes of them (`T113`).

use std::fmt;

use super::values::{
    is_binary, is_date, is_decimal, is_instant, is_integer, is_time, is_timestamp, is_uuid,
};
use super::yaml::{Node, Written};

/// The type of a column.
#[derive(Clone, Debug, Eq)]
pub enum DataType {
    /// `boolean`.
    Boolean,
    /// `int8`, `int16`, `int32` or `int64`, by its bits.
    Integer(u8),
    /// `float32` or `float64`, by its bits.
    Float(u8),
    /// `decimal(p,s)`.
    Decimal(u8, u8),
    /// `string`.
    String,
    /// `binary`.
    Binary,
    /// `date`.
    Date,
    /// `time`.
    Time,
    /// `timestamp`.
    Timestamp,
    /// `timestamptz`.
    TimestampTz,
    /// `uuid`.
    Uuid,
    /// `json`.
    Json,
    /// `{list: T}`.
    List(Box<DataType>),
    /// `{struct: {a: T}}`, in the order written, which does not count.
    Struct(Vec<(String, DataType)>),
    /// `{map: {key: T, value: U}}`.
    Map(Box<DataType>, Box<DataType>),
}

impl PartialEq for DataType {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Integer(bits), Self::Integer(others))
            | (Self::Float(bits), Self::Float(others)) => bits == others,
            (Self::Decimal(digits, scale), Self::Decimal(others, other_scale)) => {
                (digits, scale) == (others, other_scale)
            }
            (Self::List(item), Self::List(other)) => item == other,
            (Self::Map(key, value), Self::Map(other_key, other_value)) => {
                key == other_key && value == other_value
            }
            (Self::Struct(fields), Self::Struct(others)) => {
                fields.len() == others.len() && fields.iter().all(|field| others.contains(field))
            }
            _ => {
                std::mem::discriminant(self) == std::mem::discriminant(other)
                    && !matches!(
                        self,
                        Self::Integer(_)
                            | Self::Float(_)
                            | Self::Decimal(..)
                            | Self::List(_)
                            | Self::Struct(_)
                            | Self::Map(..)
                    )
            }
        }
    }
}

impl fmt::Display for DataType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Boolean => "boolean",
            Self::Integer(bits) => return write!(formatter, "int{bits}"),
            Self::Float(bits) => return write!(formatter, "float{bits}"),
            Self::Decimal(digits, scale) => return write!(formatter, "decimal({digits},{scale})"),
            Self::String => "string",
            Self::Binary => "binary",
            Self::Date => "date",
            Self::Time => "time",
            Self::Timestamp => "timestamp",
            Self::TimestampTz => "timestamptz",
            Self::Uuid => "uuid",
            Self::Json => "json",
            Self::List(item) => return write!(formatter, "{{list: {}}}", inside(item)),
            Self::Struct(fields) => {
                formatter.write_str("{struct: {")?;
                for (at, (name, field)) in fields.iter().enumerate() {
                    let before = if at > 0 { ", " } else { "" };
                    write!(formatter, "{before}{name}: {}", inside(field))?;
                }
                return formatter.write_str("}}");
            }
            Self::Map(key, value) => {
                let (key, value) = (inside(key), inside(value));
                return write!(formatter, "{{map: {{key: {key}, value: {value}}}}}");
            }
        };
        formatter.write_str(name)
    }
}

/// `data_type` as it is written inside `{ }`, where a comma needs quotes.
fn inside(data_type: &DataType) -> String {
    match data_type {
        DataType::Decimal(..) => format!("\"{data_type}\""),
        _ => data_type.to_string(),
    }
}

impl DataType {
    /// The type `node` writes, which the schema accepts; `None` for a `decimal(p,s)` with more
    /// decimals than digits.
    pub(crate) fn read(node: &Node) -> Option<Self> {
        if let Some(name) = node.text() {
            return Self::named(name);
        }
        if let Some(item) = node.get("list") {
            return Some(Self::List(Box::new(Self::read(item)?)));
        }
        if let Some(map) = node.get("map") {
            let (key, value) = (Self::read(map.get("key")?)?, Self::read(map.get("value")?)?);
            return Some(Self::Map(Box::new(key), Box::new(value)));
        }
        let fields = node.get("struct")?.entries().iter();
        let fields = fields.map(|field| Some((field.key.clone(), Self::read(&field.value)?)));
        Some(Self::Struct(fields.collect::<Option<_>>()?))
    }

    /// The simple type `name`.
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "boolean" => Self::Boolean,
            "int8" => Self::Integer(8),
            "int16" => Self::Integer(16),
            "int32" => Self::Integer(32),
            "int64" => Self::Integer(64),
            "float32" => Self::Float(32),
            "float64" => Self::Float(64),
            "string" => Self::String,
            "binary" => Self::Binary,
            "date" => Self::Date,
            "time" => Self::Time,
            "timestamp" => Self::Timestamp,
            "timestamptz" => Self::TimestampTz,
            "uuid" => Self::Uuid,
            "json" => Self::Json,
            _ => {
                let inside = name.strip_prefix("decimal(")?.strip_suffix(')')?;
                let (digits, scale) = inside.split_once(',')?;
                let (digits, scale) = (digits.parse().ok()?, scale.parse().ok()?);
                (scale <= digits).then_some(Self::Decimal(digits, scale))?
            }
        })
    }

    /// Whether every value of this type is held without loss in `target`.
    #[must_use]
    pub fn fits(&self, target: &Self) -> bool {
        match (self, target) {
            (Self::Integer(bits), Self::Integer(others))
            | (Self::Float(bits), Self::Float(others)) => bits <= others,
            (Self::Decimal(digits, scale), Self::Decimal(others, other_scale)) => {
                scale <= other_scale && digits - scale <= others - other_scale
            }
            _ => self == target,
        }
    }

    /// Whether it is `date`, `timestamp` or `timestamptz`.
    pub(crate) fn is_of_time(&self) -> bool {
        matches!(self, Self::Date | Self::Timestamp | Self::TimestampTz)
    }

    /// Whether it is `json`, a list, a `struct` or a `map`, which identify no row.
    pub(crate) fn is_nested(&self) -> bool {
        matches!(
            self,
            Self::Json | Self::List(_) | Self::Struct(_) | Self::Map(..)
        )
    }

    /// Whether `node` is a value of this type, or an empty one.
    pub(crate) fn holds(&self, node: &Node) -> bool {
        if node.written == Written::Null {
            return true;
        }
        let shaped = |read: fn(&str) -> bool| node.text().is_some_and(read);
        match self {
            Self::Json => true,
            Self::Boolean => node.bool().is_some(),
            Self::Integer(bits) => is_integer(node, *bits),
            Self::Float(_) => {
                matches!(node.written, Written::Number(_))
                    || matches!(node.text(), Some("NaN" | "Infinity" | "-Infinity"))
            }
            Self::Decimal(digits, scale) => is_decimal(node, *digits, *scale),
            Self::String => node.text().is_some(),
            Self::Binary => shaped(is_binary),
            Self::Date => shaped(is_date),
            Self::Time => shaped(is_time),
            Self::Timestamp => shaped(is_timestamp),
            Self::TimestampTz => shaped(is_instant),
            Self::Uuid => shaped(is_uuid),
            Self::List(item) => {
                let list = matches!(node.written, Written::List(_));
                list && node.items().iter().all(|value| item.holds(value))
            }
            Self::Struct(fields) => {
                let of = |name: &str| fields.iter().find(|(field, _)| field == name);
                let mut entries = node.entries().iter();
                let map = matches!(node.written, Written::Map(_));
                map && entries
                    .all(|entry| of(&entry.key).is_some_and(|(_, it)| it.holds(&entry.value)))
            }
            Self::Map(key, value) => {
                let mut entries = node.entries().iter();
                let map = matches!(node.written, Written::Map(_));
                map && entries.all(|entry| {
                    key.holds(&key.of_key(&entry.key, entry.line)) && value.holds(&entry.value)
                })
            }
        }
    }

    /// The value the key `text` of a map with keys of this type is: YAML has it as text.
    fn of_key(&self, text: &str, line: usize) -> Node {
        let as_text = Written::Text(text.to_owned());
        let written = match self {
            Self::String | Self::Json => as_text,
            _ => match serde_json::from_str(text) {
                Ok(serde_json::Value::Bool(value)) => Written::Bool(value),
                Ok(serde_json::Value::Number(_)) => Written::Number(text.trim().to_owned()),
                _ => as_text,
            },
        };
        Node { line, written }
    }
}

#[cfg(test)]
mod tests {
    use super::DataType;
    use crate::pauta::yaml::read;

    fn data_type(text: &str) -> DataType {
        DataType::read(&read(text.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn mg_req_0604_4_two_types_are_one_only_when_each_part_is() {
        let all = [
            "string",
            "date",
            "int32",
            "int64",
            "float32",
            "float64",
            "\"decimal(9,2)\"",
            "\"decimal(9,3)\"",
            "\"decimal(8,2)\"",
            "{list: int32}",
            "{list: int64}",
            "{map: {key: string, value: int32}}",
            "{map: {key: string, value: int64}}",
            "{map: {key: date, value: int32}}",
            "{struct: {a: int32}}",
            "{struct: {a: int64}}",
            "{struct: {b: int32}}",
            "{struct: {a: int32, b: date}}",
        ];
        for (at, one) in all.iter().enumerate() {
            for (of, other) in all.iter().enumerate() {
                assert_eq!(
                    data_type(one) == data_type(other),
                    at == of,
                    "{one} {other}"
                );
            }
        }
        // The order of the fields does not count.
        let turned = data_type("{struct: {b: date, a: int32}}");
        assert_eq!(turned, data_type("{struct: {a: int32, b: date}}"));
    }

    fn holds(of: &str, value: &str) -> bool {
        data_type(of).holds(&read(value.as_bytes()).unwrap())
    }

    #[test]
    fn mg_req_0600_4_a_written_value_is_of_its_type() {
        let good = [
            ("boolean", "true"),
            ("int8", "-128"),
            ("int64", "9223372036854775807"),
            ("int32", "1.0"),
            ("int32", "1e3"),
            ("float32", "0.5"),
            ("float64", "\"NaN\""),
            ("decimal(18,2)", "\"10.50\""),
            ("decimal(18,2)", "10"),
            ("decimal(10,8)", "0.00000010"),
            ("decimal(38,0)", "12345678901234567890123456789012345678"),
            ("decimal(2,2)", "\"0.25\""),
            ("string", "\"\""),
            ("binary", "\"00fF\""),
            ("date", "2024-02-29"),
            ("time", "\"13:45:00.123456\""),
            ("timestamp", "\"2026-01-31T13:45:00\""),
            ("timestamptz", "\"2026-01-31T13:45:00Z\""),
            ("timestamptz", "\"2026-01-31T13:45:00.5-05:30\""),
            ("uuid", "\"6f1c1f5e-0000-4000-8000-0123456789ab\""),
            ("json", "[1, {a: b}]"),
            ("{list: int8}", "[1, null]"),
            ("{struct: {a: int8, b: string}}", "{b: x}"),
            ("{map: {key: int32, value: string}}", "{\"1\": a}"),
            ("{map: {key: date, value: string}}", "{\"2026-01-01\": a}"),
            ("int8", "null"),
        ];
        for (of, value) in good {
            assert!(holds(of, value), "{value} is a {of}");
        }
    }

    #[test]
    fn mg_req_0600_4_a_written_value_of_another_type_is_told() {
        let bad = [
            ("boolean", "\"true\""),
            ("int8", "128"),
            ("int8", "-129"),
            ("int64", "9223372036854775808"),
            ("int64", "1.7"),
            ("int64", "\"5\""),
            ("float64", "\"1\""),
            ("decimal(18,2)", "\"10.555\""),
            ("decimal(18,2)", "1.5"),
            ("decimal(4,2)", "100"),
            ("decimal(4,2)", "\"1e1\""),
            ("decimal(4,2)", "1e2000"),
            ("decimal(4,2)", "\"\""),
            ("string", "1"),
            ("binary", "\"0\""),
            ("binary", "\"0g\""),
            ("date", "2026-02-29"),
            ("date", "0000-01-01"),
            ("date", "2026-1-01"),
            ("date", "january"),
            ("time", "\"13:45\""),
            ("time", "\"24:00:00\""),
            ("time", "\"13:45:00.\""),
            ("time", "\"13:45:00.1234567\""),
            ("timestamp", "\"2026-01-31 13:45:00\""),
            ("timestamptz", "\"2026-01-31T13:45:00\""),
            ("timestamptz", "\"2026-01-31T13:45:00+24:00\""),
            ("timestamptz", "\"Z\""),
            ("timestamptz", "\"ñ\""),
            ("uuid", "\"6f1c\""),
            ("{list: int8}", "1"),
            ("{list: int8}", "[a]"),
            ("{struct: {a: int8}}", "{b: 1}"),
            ("{struct: {a: int8}}", "[1]"),
            ("{map: {key: int32, value: string}}", "{\"a\": a}"),
            ("{map: {key: int32, value: string}}", "[a]"),
        ];
        for (of, value) in bad {
            assert!(!holds(of, value), "{value} is no {of}");
        }
    }

    #[test]
    fn mg_req_0604_4_a_type_fits_in_a_wider_one_only() {
        let fits = |from: &str, to: &str| data_type(from).fits(&data_type(to));
        assert!(fits("int8", "int8") && fits("int8", "int64") && !fits("int64", "int32"));
        assert!(fits("float32", "float64") && !fits("float64", "float32"));
        assert!(fits("decimal(10,2)", "decimal(18,2)") && fits("decimal(10,2)", "decimal(12,4)"));
        assert!(!fits("decimal(10,2)", "decimal(10,4)") && !fits("decimal(10,2)", "decimal(18,1)"));
        assert!(!fits("int8", "float64") && !fits("int32", "decimal(18,0)"));
        assert!(!fits("date", "timestamp") && !fits("string", "json"));
        assert!(!fits("{list: int8}", "{list: int16}") && fits("{list: int8}", "{list: int8}"));
        let one = "{struct: {a: int8, b: string}}";
        assert!(fits(one, "{struct: {b: string, a: int8}}"));
        assert!(!fits(one, "{struct: {a: int8}}") && !fits(one, "{struct: {a: int8, c: string}}"));
        let map = "{map: {key: int8, value: string}}";
        assert!(fits(map, map) && !fits(map, "{map: {key: int8, value: date}}"));
    }

    #[test]
    fn mg_req_0600_a_type_is_told_as_it_is_written() {
        let written = [
            "boolean",
            "int16",
            "float32",
            "decimal(18,2)",
            "string",
            "binary",
            "date",
            "time",
            "timestamp",
            "timestamptz",
            "uuid",
            "json",
            "{list: \"decimal(4,2)\"}",
            "{struct: {a: int8, b: {list: string}}}",
            "{map: {key: string, value: int64}}",
        ];
        for text in written {
            assert_eq!(data_type(text).to_string(), text);
        }
    }
}
