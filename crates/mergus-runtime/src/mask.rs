//! The mask of an `allow` column in the raw of a `dev-*` environment (MG-REQ-1205.3): its
//! values are replaced, before raw is written, by values that tell nobody apart but stay
//! equal when they were, in every table.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, ArrowPrimitiveType, AsArray, Int64Array, PrimitiveArray, StringArray,
    new_null_array,
};
use arrow::compute::cast;
use arrow::datatypes::{
    DataType, Date32Type, TimeUnit, TimestampMicrosecondType, TimestampMillisecondType,
    TimestampNanosecondType, TimestampSecondType,
};
use arrow::error::ArrowError;
use mergus_project::Source;
use mergus_security::{PiiDecision, PiiDecisions, PiiKey};
use mergus_source::{DeclaredTable, DeletePolicy, load_options};

/// The DuckDB types of integers.
const INTEGERS: [&str; 11] = [
    "TINYINT",
    "SMALLINT",
    "INTEGER",
    "BIGINT",
    "HUGEINT",
    "UTINYINT",
    "USMALLINT",
    "UINTEGER",
    "UBIGINT",
    "UHUGEINT",
    "BIGNUM",
];

/// The seconds of a day.
const DAY: i64 = 86_400;

/// How the values of a column are masked, by its DuckDB type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mask {
    /// A text: the pseudonym of its value.
    Text,
    /// An integer: a number from the HMAC of its text, a `BIGINT`.
    Integer,
    /// A date or a timestamp: the first instant of its year.
    Year,
    /// Any other type: NULL.
    Null,
}

impl Mask {
    /// The mask of a column of the DuckDB type `data_type`.
    pub(crate) fn of(data_type: &str) -> Self {
        if data_type == "VARCHAR" {
            Self::Text
        } else if INTEGERS.contains(&data_type) {
            Self::Integer
        } else if data_type == "DATE" || data_type.starts_with("TIMESTAMP") {
            Self::Year
        } else {
            Self::Null
        }
    }

    /// The DuckDB type raw holds the masked values of a column of `data_type` in.
    pub(crate) fn raw_type(data_type: &str) -> String {
        match Self::of(data_type) {
            Self::Integer => "BIGINT".to_owned(),
            _ => data_type.to_owned(),
        }
    }

    /// `column` masked with `key`. The integers of a column are given in any type whose text
    /// is theirs.
    pub(crate) fn apply(self, key: &PiiKey, column: &ArrayRef) -> Result<ArrayRef, ArrowError> {
        match self {
            Self::Null => Ok(new_null_array(column.data_type(), column.len())),
            Self::Year => years(column),
            Self::Text => {
                let text = cast(column, &DataType::Utf8)?;
                let masked: StringArray = text
                    .as_string::<i32>()
                    .iter()
                    .map(|value| key.pseudonym(None, value))
                    .collect();
                Ok(Arc::new(masked))
            }
            Self::Integer => {
                let text = cast(column, &DataType::Utf8)?;
                let masked: Int64Array = text
                    .as_string::<i32>()
                    .iter()
                    .map(|value| value.map(|value| key.masked_integer(value)))
                    .collect();
                Ok(Arc::new(masked))
            }
        }
    }
}

/// `column`, dates or timestamps, each at the first instant of its year in UTC.
fn years(column: &ArrayRef) -> Result<ArrayRef, ArrowError> {
    match column.data_type() {
        DataType::Date32 => Ok(floored::<Date32Type>(column, 1, |days| {
            i32::try_from(days).ok()
        })),
        DataType::Timestamp(TimeUnit::Second, _) => {
            Ok(floored::<TimestampSecondType>(column, DAY, Some))
        }
        DataType::Timestamp(TimeUnit::Millisecond, _) => Ok(floored::<TimestampMillisecondType>(
            column,
            DAY * 1_000,
            Some,
        )),
        DataType::Timestamp(TimeUnit::Microsecond, _) => Ok(floored::<TimestampMicrosecondType>(
            column,
            DAY * 1_000_000,
            Some,
        )),
        DataType::Timestamp(TimeUnit::Nanosecond, _) => Ok(floored::<TimestampNanosecondType>(
            column,
            DAY * 1_000_000_000,
            Some,
        )),
        other => Err(ArrowError::InvalidArgumentError(format!(
            "`{other}` is not the type of a date or a timestamp"
        ))),
    }
}

/// The values of `column`, of `day` units a day, at the start of their year; one whose year
/// starts before the first value of the type is NULL.
fn floored<T: ArrowPrimitiveType>(
    column: &ArrayRef,
    day: i64,
    native: impl Fn(i64) -> Option<T::Native>,
) -> ArrayRef
where
    T::Native: Into<i64>,
{
    let values: PrimitiveArray<T> = column
        .as_primitive::<T>()
        .iter()
        .map(|value| {
            let days = year_start(value?.into().div_euclid(day));
            days.checked_mul(day).and_then(&native)
        })
        .collect();
    Arc::new(values.with_data_type(column.data_type().clone()))
}

/// The day, counted from 1970-01-01, of January 1 of the year of the day `days`, in the
/// proleptic Gregorian calendar.
fn year_start(days: i64) -> i64 {
    // 1970-01-01 is the day 719_162 from 0001-01-01.
    let from_first = days + 719_162;
    // The day January 1 is, after `years` whole years from 0001-01-01.
    let start = |years: i64| {
        years * 365 + years.div_euclid(4) - years.div_euclid(100) + years.div_euclid(400)
    };
    // 146_097 days are 400 years: the guess is a year early at most, never late.
    let guess = (from_first * 400).div_euclid(146_097);
    let next = start(guess + 1);
    let first = if next <= from_first {
        next
    } else {
        start(guess)
    };
    first - 719_162
}

/// `table` of `source` as a load whose pseudonyms take `key` reads it: whole, as a table
/// without `key`, when `key` masks an `allow` column that is its key, its incremental or its
/// delete column, so that no masked value is compared with a source (MG-REQ-1205.4); `None`
/// when it is read as declared.
pub(crate) fn read_whole(
    source: &Source,
    table: &DeclaredTable,
    key: Option<&PiiKey>,
) -> Option<DeclaredTable> {
    if !key.is_some_and(PiiKey::masks) {
        return None;
    }
    let decisions = PiiDecisions::of(source).table(&table.name);
    let masked = |column: &String| decisions.get(column) == Some(&PiiDecision::Allow);
    let deletes = match load_options(source, table).deletes {
        DeletePolicy::Column(column) => masked(&column),
        _ => false,
    };
    let compares = table.key.iter().chain(&table.incremental).any(masked);
    (compares || deletes).then(|| DeclaredTable {
        key: Vec::new(),
        incremental: None,
        ..table.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow::array::{Date32Array, TimestampMicrosecondArray};

    #[test]
    fn mg_req_1205_3_a_date_becomes_the_first_day_of_its_year() {
        // 1969-12-31, 1970-01-01, 2000-12-31, 2024-02-29, 2026-01-01, 0000-12-31, a leap
        // year, and the infinities.
        let days = [-1, 0, 11_322, 19_782, 20_454, -719_163, i32::MAX, -i32::MAX];
        let column: ArrayRef = Arc::new(Date32Array::from(days.to_vec()));
        let masked = Mask::Year.apply(&key(), &column).unwrap();
        let masked: Vec<Option<i32>> = masked.as_primitive::<Date32Type>().iter().collect();
        assert_eq!(
            masked[..6],
            [
                Some(-365),
                Some(0),
                Some(10_957),
                Some(19_723),
                Some(20_454),
                Some(-719_528)
            ]
        );
        assert!(masked[6].is_none_or(|day| i32::MAX - day < 366));
        assert_eq!(masked[7], None);
    }

    #[test]
    fn mg_req_1205_3_a_timestamp_keeps_its_type() {
        let at = 1_767_225_600_000_000 + 5;
        let column: ArrayRef =
            Arc::new(TimestampMicrosecondArray::from(vec![Some(at), None]).with_timezone("UTC"));
        let masked = Mask::Year.apply(&key(), &column).unwrap();
        assert_eq!(masked.data_type(), column.data_type());
        let masked = masked.as_primitive::<TimestampMicrosecondType>();
        assert_eq!(
            masked.iter().collect::<Vec<_>>(),
            [Some(1_767_225_600_000_000), None]
        );
    }

    /// A timestamp of any unit becomes January 1 of its year at midnight.
    #[test]
    fn mg_req_1205_3_every_unit_of_a_timestamp_is_floored() {
        // 2026-07-01 12:00:00 and 2026-01-01, in seconds.
        let (at, year) = (1_782_907_200, 1_767_225_600);
        for (unit, a_second) in [
            (TimeUnit::Second, 1),
            (TimeUnit::Millisecond, 1_000),
            (TimeUnit::Microsecond, 1_000_000),
            (TimeUnit::Nanosecond, 1_000_000_000),
        ] {
            let of_unit = |seconds: i64| {
                let values = arrow::array::Int64Array::from(vec![seconds * a_second]);
                cast(&values, &DataType::Timestamp(unit, None)).unwrap()
            };
            let masked = Mask::Year.apply(&key(), &of_unit(at)).unwrap();
            assert_eq!(&masked, &of_unit(year), "{unit:?}");
        }
    }

    #[test]
    fn mg_req_1205_3_every_integer_type_is_masked_as_one() {
        for data_type in INTEGERS {
            assert_eq!(Mask::of(data_type), Mask::Integer);
            assert_eq!(Mask::raw_type(data_type), "BIGINT");
        }
        assert_eq!(Mask::of("DECIMAL(38,0)"), Mask::Null);
        let small: ArrayRef = Arc::new(arrow::array::Int16Array::from(vec![Some(42), None]));
        let text: ArrayRef = Arc::new(StringArray::from(vec![Some("42"), None]));
        let masked = Mask::Integer.apply(&key(), &small).unwrap();
        assert_eq!(&masked, &Mask::Integer.apply(&key(), &text).unwrap());
        let masked = masked.as_primitive::<arrow::datatypes::Int64Type>();
        assert!((0..1_000_000_000_000_000).contains(&masked.value(0)));
        assert!(masked.is_null(1));
    }

    /// MG-REQ-1205.4: a masked key, incremental or delete column is compared with nothing.
    #[test]
    fn mg_req_1205_4_a_masked_compared_column_reads_whole() {
        let whole = |masked: &str| {
            let value = serde_json::json!({
                "kind": "database",
                "tables": { "sales": {
                    "key": "id", "incremental": "at", "deletes": "column:gone",
                } },
                "pii": { (format!("sales.{masked}")): { "allow": true, "reason": "needed" } },
            });
            let source = Source {
                name: "erp".to_owned(),
                file: mergus_project::ConfigFile {
                    path: "sources/erp.toml".to_owned(),
                    canonical: value.to_string(),
                    value,
                },
            };
            let table = mergus_source::declared_tables(&source).remove(0);
            read_whole(&source, &table, Some(&key())).map(|whole| (whole.key, whole.incremental))
        };
        for masked in ["id", "at", "gone"] {
            assert_eq!(whole(masked), Some((Vec::new(), None)), "{masked}");
        }
        assert_eq!(whole("city"), None);
    }

    fn key() -> PiiKey {
        PiiKey::dev("0123456789abcdef0123456789abcdef".to_owned().into()).unwrap()
    }
}
