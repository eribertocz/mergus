//! The logical type of a storage type (MG-REQ-0215).

use mergus_contracts::names::catalog::{
    BITS, ELEMENT, KIND, PRECISION, SCALE, SIGNED, WITH_TIME_ZONE, kind, precision,
};
use serde_json::{Map, Value, json};

/// The largest precision of a decimal type.
const MAX_DECIMAL_PRECISION: u8 = 38;

/// The precision of a timestamp type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimePrecision {
    /// Seconds.
    S,
    /// Milliseconds.
    Ms,
    /// Microseconds.
    Us,
    /// Nanoseconds.
    Ns,
}

/// A logical type of `catalog_schema`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogicalType {
    /// `boolean`.
    Boolean,
    /// `text`.
    Text,
    /// `date`.
    Date,
    /// `time`.
    Time,
    /// `interval`.
    Interval,
    /// `binary`.
    Binary,
    /// `uuid`.
    Uuid,
    /// `unsupported`: a storage type the table of MG-REQ-0215 does not list.
    Unsupported,
    /// `integer` of 8, 16, 32, 64 or 128 bits.
    Integer {
        /// The number of bits.
        bits: u8,
        /// Whether it is signed.
        signed: bool,
    },
    /// `decimal(precision, scale)`.
    Decimal {
        /// The precision, 1 to 38.
        precision: u8,
        /// The scale, at most the precision.
        scale: u8,
    },
    /// `float` of 32 or 64 bits.
    Float {
        /// The number of bits.
        bits: u8,
    },
    /// `timestamp`.
    Timestamp {
        /// The precision.
        precision: TimePrecision,
        /// Whether it carries a time zone.
        with_time_zone: bool,
    },
    /// `list(element)`.
    List(Box<LogicalType>),
}

impl LogicalType {
    /// Returns the type as `catalog_schema` writes it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Self::Integer { bits, signed } => {
                json!({KIND: kind::INTEGER, BITS: bits, SIGNED: signed})
            }
            Self::Decimal { precision, scale } => {
                json!({KIND: kind::DECIMAL, PRECISION: precision, SCALE: scale})
            }
            Self::Float { bits } => json!({KIND: kind::FLOAT, BITS: bits}),
            Self::Timestamp {
                precision,
                with_time_zone,
            } => json!({
                KIND: kind::TIMESTAMP,
                PRECISION: precision_name(*precision),
                WITH_TIME_ZONE: with_time_zone,
            }),
            Self::List(element) => json!({KIND: kind::LIST, ELEMENT: element.to_json()}),
            simple => {
                let mut object = Map::new();
                object.insert(KIND.to_owned(), Value::from(simple_kind(simple)));
                Value::Object(object)
            }
        }
    }
}

fn precision_name(value: TimePrecision) -> &'static str {
    match value {
        TimePrecision::S => precision::S,
        TimePrecision::Ms => precision::MS,
        TimePrecision::Us => precision::US,
        TimePrecision::Ns => precision::NS,
    }
}

fn simple_kind(value: &LogicalType) -> &'static str {
    match value {
        LogicalType::Boolean => kind::BOOLEAN,
        LogicalType::Text => kind::TEXT,
        LogicalType::Date => kind::DATE,
        LogicalType::Time => kind::TIME,
        LogicalType::Interval => kind::INTERVAL,
        LogicalType::Binary => kind::BINARY,
        LogicalType::Uuid => kind::UUID,
        _ => kind::UNSUPPORTED,
    }
}

/// Returns the logical type of the storage type `storage`, as the storage names it, such as
/// `DECIMAL(18,2)` or `INTEGER[]` (MG-REQ-0215). Case and surrounding spaces are ignored. A
/// type the table does not list, and a list of such a type, is [`LogicalType::Unsupported`].
#[must_use]
pub fn logical_type(storage: &str) -> LogicalType {
    let upper = storage.trim().to_ascii_uppercase();
    if let Some(element) = list_element(&upper) {
        return match logical_type(element) {
            LogicalType::Unsupported => LogicalType::Unsupported,
            element => LogicalType::List(Box::new(element)),
        };
    }
    if let Some(arguments) = upper
        .strip_prefix("DECIMAL(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return decimal(arguments);
    }
    scalar(&upper)
}

/// The element of `T[]` or `LIST(T)`.
fn list_element(upper: &str) -> Option<&str> {
    upper.strip_suffix("[]").or_else(|| {
        upper
            .strip_prefix("LIST(")
            .and_then(|rest| rest.strip_suffix(')'))
    })
}

fn decimal(arguments: &str) -> LogicalType {
    let mut parts = arguments.split(',').map(|part| part.trim().parse::<u8>());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(precision)), Some(Ok(scale)), None)
            if (1..=MAX_DECIMAL_PRECISION).contains(&precision) && scale <= precision =>
        {
            LogicalType::Decimal { precision, scale }
        }
        _ => LogicalType::Unsupported,
    }
}

fn scalar(upper: &str) -> LogicalType {
    let integer = |bits, signed| LogicalType::Integer { bits, signed };
    let timestamp = |precision, with_time_zone| LogicalType::Timestamp {
        precision,
        with_time_zone,
    };
    match upper {
        "TINYINT" => integer(8, true),
        "SMALLINT" => integer(16, true),
        "INTEGER" => integer(32, true),
        "BIGINT" => integer(64, true),
        "HUGEINT" => integer(128, true),
        "UTINYINT" => integer(8, false),
        "USMALLINT" => integer(16, false),
        "UINTEGER" => integer(32, false),
        "UBIGINT" => integer(64, false),
        "UHUGEINT" => integer(128, false),
        "FLOAT" => LogicalType::Float { bits: 32 },
        "DOUBLE" => LogicalType::Float { bits: 64 },
        "VARCHAR" => LogicalType::Text,
        "BLOB" => LogicalType::Binary,
        "UUID" => LogicalType::Uuid,
        "BOOLEAN" => LogicalType::Boolean,
        "DATE" => LogicalType::Date,
        "TIME" => LogicalType::Time,
        "INTERVAL" => LogicalType::Interval,
        "TIMESTAMP" => timestamp(TimePrecision::Us, false),
        "TIMESTAMP_S" => timestamp(TimePrecision::S, false),
        "TIMESTAMP_MS" => timestamp(TimePrecision::Ms, false),
        "TIMESTAMP_NS" => timestamp(TimePrecision::Ns, false),
        "TIMESTAMPTZ" | "TIMESTAMP WITH TIME ZONE" => timestamp(TimePrecision::Us, true),
        "TIMESTAMPTZ_NS" => timestamp(TimePrecision::Ns, true),
        _ => LogicalType::Unsupported,
    }
}
