//! The cells of a column as an Arrow array of the type raw holds. A cell that does not fit is
//! named, never made `NULL` (MG-REQ-0461.4).

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, BooleanArray, Date32Array, Float64Array, Int64Array, StringArray,
    Time64MicrosecondArray, TimestampMicrosecondArray,
};
use arrow::compute::cast;
use arrow::datatypes::{DataType, TimeUnit};
use arrow::error::ArrowError;

use super::cell::Value;
use super::forms::TextForms;

/// The first whole number a `BIGINT` does not hold: 2^63.
const TOO_BIG: f64 = 9_223_372_036_854_775_808.0;

/// The values of a column, before they are an array.
pub(crate) enum Column {
    /// `BIGINT`.
    Whole(Vec<Option<i64>>),
    /// `DOUBLE`.
    Number(Vec<Option<f64>>),
    /// `BOOLEAN`.
    Bool(Vec<Option<bool>>),
    /// `DATE`.
    Day(Vec<Option<i32>>),
    /// `TIMESTAMP`.
    Instant(Vec<Option<i64>>),
    /// `TIME`.
    Time(Vec<Option<i64>>),
    /// `VARCHAR`, and each other type, which its text casts to.
    Text(Vec<Option<String>>, DataType),
}

impl Column {
    /// An empty column of `data_type`.
    pub(crate) fn new(data_type: &DataType) -> Self {
        match data_type {
            DataType::Int64 => Self::Whole(Vec::new()),
            DataType::Float64 => Self::Number(Vec::new()),
            DataType::Boolean => Self::Bool(Vec::new()),
            DataType::Date32 => Self::Day(Vec::new()),
            DataType::Timestamp(TimeUnit::Microsecond, None) => Self::Instant(Vec::new()),
            DataType::Time64(TimeUnit::Microsecond) => Self::Time(Vec::new()),
            other => Self::Text(Vec::new(), other.clone()),
        }
    }

    /// Adds `value`, and says whether it fits the type; one that does not is added empty.
    pub(crate) fn push(&mut self, value: &Value, forms: &TextForms) -> bool {
        // An error and a formula without value are empty here: `errors` let them pass.
        let empty = matches!(value, Value::Empty | Value::Error(_) | Value::Uncomputed);
        match self {
            Self::Whole(column) => put(column, whole(value, forms), empty),
            Self::Number(column) => put(column, number(value, forms), empty),
            Self::Bool(column) => {
                let found = match value {
                    Value::Bool(value) => Some(*value),
                    _ => None,
                };
                put(column, found, empty)
            }
            Self::Day(column) => {
                let found = match day(value, forms) {
                    Some(Value::Day(day)) => i32::try_from(day).ok(),
                    _ => None,
                };
                put(column, found, empty)
            }
            Self::Instant(column) => {
                let found = match day(value, forms) {
                    Some(Value::Day(day)) => Some(day * super::cell::DAY_MICROS),
                    Some(Value::Instant(micros)) => Some(micros),
                    _ => None,
                };
                put(column, found, empty)
            }
            Self::Time(column) => {
                let found = match value {
                    Value::Time(micros) => Some(*micros),
                    _ => None,
                };
                put(column, found, empty)
            }
            Self::Text(column, DataType::Utf8) => put(column, value.shown(), empty),
            Self::Text(column, _) => put(column, plain(value, forms), empty),
        }
    }

    /// The array of the values, and the places of those that do not cast to its type.
    pub(crate) fn finish(self) -> Result<(ArrayRef, Vec<usize>), ArrowError> {
        let array: ArrayRef = match self {
            Self::Whole(column) => Arc::new(Int64Array::from(column)),
            Self::Number(column) => Arc::new(Float64Array::from(column)),
            Self::Bool(column) => Arc::new(BooleanArray::from(column)),
            Self::Day(column) => Arc::new(Date32Array::from(column)),
            Self::Instant(column) => Arc::new(TimestampMicrosecondArray::from(column)),
            Self::Time(column) => Arc::new(Time64MicrosecondArray::from(column)),
            Self::Text(column, data_type) => {
                let text = StringArray::from(column);
                let array = cast(&text, &data_type)?;
                let unfit = (0..text.len())
                    .filter(|row| array.is_null(*row) && !text.is_null(*row))
                    .collect();
                return Ok((array, unfit));
            }
        };
        Ok((array, Vec::new()))
    }
}

/// Adds `found` to `column`, and says whether a value was found or there was none, as `empty`
/// tells.
fn put<T>(column: &mut Vec<Option<T>>, found: Option<T>, empty: bool) -> bool {
    let fits = found.is_some() || empty;
    column.push(found);
    fits
}

/// The whole number of `value`.
fn whole(value: &Value, forms: &TextForms) -> Option<i64> {
    match value {
        Value::Number(number) if number.fract() == 0.0 && (-TOO_BIG..TOO_BIG).contains(number) => {
            // Whole and in range, so the cast is exact.
            Some(*number as i64)
        }
        Value::Text(text) => forms.whole(text),
        _ => None,
    }
}

/// The number of `value`.
fn number(value: &Value, forms: &TextForms) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number),
        Value::Text(text) => forms.number(text),
        _ => None,
    }
}

/// The date of `value`, with its time of day if it has one.
fn day(value: &Value, forms: &TextForms) -> Option<Value> {
    match value {
        Value::Day(_) | Value::Instant(_) => Some(value.clone()),
        Value::Text(text) => forms.date(text),
        _ => None,
    }
}

/// The text of `value` that a type declared in `columns` is cast from: a number or date
/// written in the forms of the table is written as every type reads it.
fn plain(value: &Value, forms: &TextForms) -> Option<String> {
    let read = match value {
        Value::Text(text) => forms
            .date(text)
            .or_else(|| forms.number(text).map(Value::Number)),
        _ => None,
    };
    read.as_ref().unwrap_or(value).shown()
}

#[cfg(test)]
mod tests {
    use arrow::array::{Array, AsArray};
    use arrow::datatypes::{DataType, Decimal128Type};

    use super::{Column, TextForms, Value};

    #[test]
    fn mg_req_0461_4_a_value_that_does_not_fit_is_told() {
        let forms = TextForms::default();
        let fits = |data_type: &DataType, value: Value| Column::new(data_type).push(&value, &forms);
        assert!(fits(&DataType::Int64, Value::Number(3.0)));
        assert!(!fits(&DataType::Int64, Value::Number(3.5)));
        assert!(!fits(&DataType::Int64, Value::Text("3".to_owned())));
        assert!(!fits(&DataType::Date32, Value::Instant(1)));
        assert!(!fits(&DataType::Boolean, Value::Number(1.0)));
        assert!(fits(&DataType::Boolean, Value::Empty));
        let mut column = Column::new(&DataType::Decimal128(10, 2));
        for value in [
            Value::Number(1.5),
            Value::Text("x".to_owned()),
            Value::Empty,
        ] {
            column.push(&value, &forms);
        }
        let (array, unfit) = column.finish().unwrap();
        assert_eq!(array.as_primitive::<Decimal128Type>().value(0), 150);
        assert!(array.is_null(2));
        assert_eq!(unfit, [1]);
    }

    #[test]
    fn mg_req_0461_4_a_text_in_the_forms_of_the_table_is_its_value() {
        let forms = TextForms {
            dates: Some("%d/%m/%Y".to_owned()),
            decimal: Some(",".to_owned()),
        };
        let text = |text: &str| Value::Text(text.to_owned());
        let mut whole = Column::new(&DataType::Int64);
        assert!(whole.push(&text("1.234"), &forms));
        assert!(!whole.push(&text("1,5"), &forms));
        let mut decimal = Column::new(&DataType::Decimal128(10, 2));
        decimal.push(&text("1.234,5"), &forms);
        let (array, unfit) = decimal.finish().unwrap();
        assert_eq!(array.as_primitive::<Decimal128Type>().value(0), 123_450);
        assert_eq!(unfit, Vec::<usize>::new());
    }
}
