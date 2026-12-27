//! Exact values: a table reaches DuckDB, and leaves it, in the types its schema declares, or
//! the step fails (MG-REQ-0180).

use mergus_contracts::{Text, text};
use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, AsArray, make_array};
use arrow::compute::{CastOptions, cast, cast_with_options};
use arrow::datatypes::{DataType, Decimal128Type, Field, Schema, SchemaRef};
use arrow::record_batch::RecordBatch;
use mergus_ports::SqlText;
use mergus_ports::types::{self, Carried};

use crate::EngineError;

/// Returns the type DuckDB describes for the column that holds every value of `data_type`
/// exactly, or why there is none.
pub(crate) fn duckdb_type(data_type: &DataType) -> Result<SqlText, Text> {
    types::duckdb_type(data_type).ok_or_else(|| {
        text!(
            "engine-duckdb-no-exact-type",
            data_type = data_type.to_string()
        )
    })
}

/// The digits of a `DECIMAL(38,0)`, the widest type a run holds an integer in.
const DIGITS: u8 = 38;

/// `batch`, rows DuckDB gives, with each column of a type a run holds as another one
/// (MG-REQ-0604.2) in that other type: `described` gives the DuckDB type of each column, by
/// name. DuckDB gives a 128-bit integer to Arrow as a decimal of 38 digits whatever its
/// value, and the largest unsigned ones as negative ones, so each value is checked. `table`
/// names the table in errors.
pub(crate) fn held(
    table: &str,
    batch: &RecordBatch,
    described: &BTreeMap<String, String>,
) -> Result<RecordBatch, EngineError> {
    let schema = batch.schema();
    let mut fields = Vec::with_capacity(schema.fields().len());
    let mut columns = Vec::with_capacity(schema.fields().len());
    for (field, column) in schema.fields().iter().zip(batch.columns()) {
        let actual = described.get(field.name()).map_or("", String::as_str);
        let column = match types::carried(actual) {
            Carried::As(_) => {
                held_values(column, actual).map_err(|e| unrepresentable(table, field.name(), e))?
            }
            _ => Arc::clone(column),
        };
        let data_type = column.data_type().clone();
        fields.push(field.as_ref().clone().with_data_type(data_type));
        columns.push(column);
    }
    RecordBatch::try_new(Arc::new(Schema::new(fields)), columns)
        .map_err(|error| unrepresentable(table, "", Text::verbatim(error.to_string())))
}

/// The values of `column`, of the DuckDB type `actual`, in the type a run holds them in.
fn held_values(column: &ArrayRef, actual: &str) -> Result<ArrayRef, Text> {
    if let Some(integers) = column.as_primitive_opt::<Decimal128Type>() {
        let limit = 10_u128.pow(u32::from(DIGITS));
        for value in integers.iter().flatten() {
            let (fits, shown) = if actual == "UHUGEINT" {
                let value = value.cast_unsigned();
                (value < limit, value.to_string())
            } else {
                (value.unsigned_abs() < limit, value.to_string())
            };
            if !fits {
                return Err(text!(
                    "engine-duckdb-too-many-digits",
                    actual,
                    shown,
                    digits = DIGITS
                ));
            }
        }
        return Ok(Arc::clone(column));
    }
    if *column.data_type() == DataType::Null {
        return cast(column, &DataType::Int32).map_err(|error| Text::verbatim(error.to_string()));
    }
    Ok(Arc::clone(column))
}

/// Returns `batch` with each column in the type `schema` declares for it, matched by name.
/// `table` names the table in errors.
///
/// A column already in its type is kept. Another is converted only when every value comes
/// back unchanged when converted back and no value becomes NULL. A timestamp with a time zone
/// gets the declared one on the same instants: DuckDB, and the tables it stores, keep only the
/// instant and give it back in UTC.
pub(crate) fn conform(
    table: &str,
    batch: &RecordBatch,
    schema: &SchemaRef,
) -> Result<RecordBatch, EngineError> {
    let mut columns = Vec::with_capacity(schema.fields().len());
    for field in schema.fields() {
        let fail = |reason: Text| unrepresentable(table, field.name(), reason);
        let column = batch
            .column_by_name(field.name())
            .ok_or_else(|| fail(text!("engine-duckdb-rows-lack-column")))?;
        duckdb_type(field.data_type()).map_err(fail)?;
        columns.push(convert(column, field).map_err(fail)?);
    }
    RecordBatch::try_new(nullable(schema), columns)
        .map_err(|error| unrepresentable(table, "", Text::verbatim(error.to_string())))
}

/// Returns `schema` with every column nullable, as DuckDB gives its columns back.
pub(crate) fn nullable(schema: &Schema) -> SchemaRef {
    let fields: Vec<Field> = schema
        .fields()
        .iter()
        .map(|field| field.as_ref().clone().with_nullable(true))
        .collect();
    Arc::new(Schema::new(fields))
}

/// Returns the error of a value of `column` of `table` that cannot be represented.
pub(crate) fn unrepresentable(table: &str, column: &str, reason: Text) -> EngineError {
    EngineError::Unrepresentable {
        table: table.to_owned(),
        column: column.to_owned(),
        reason,
    }
}

/// Converts `column` to the type of `field`, or says which value cannot be.
fn convert(column: &ArrayRef, field: &Field) -> Result<ArrayRef, Text> {
    let source = column.data_type();
    let target = field.data_type();
    if source == target {
        return Ok(Arc::clone(column));
    }
    if let (DataType::Timestamp(from_unit, from), DataType::Timestamp(to_unit, to)) =
        (source, target)
        && from != to
    {
        return match (from, to) {
            (Some(_), Some(_)) if from_unit == to_unit => {
                let data = column
                    .to_data()
                    .into_builder()
                    .data_type(target.clone())
                    .build()
                    .map_err(|error| Text::verbatim(error.to_string()))?;
                Ok(make_array(data))
            }
            _ => Err(text!(
                "engine-duckdb-loses-zone",
                source = source.to_string(),
                target = target.to_string()
            )),
        };
    }
    let options = CastOptions {
        safe: true,
        ..CastOptions::default()
    };
    let cast = |array: &ArrayRef, to: &DataType| {
        cast_with_options(array, to, &options).map_err(|_| {
            text!(
                "engine-duckdb-not-exact",
                source = source.to_string(),
                target = target.to_string()
            )
        })
    };
    let converted = cast(column, target)?;
    let back = cast(&converted, source)?;
    for row in 0..column.len() {
        let lost = converted.is_null(row) && !column.is_null(row);
        if lost || !same(column, &back, row) {
            return Err(text!(
                "engine-duckdb-row-not-exact",
                source = source.to_string(),
                row,
                target = target.to_string()
            ));
        }
    }
    Ok(converted)
}

/// Returns whether row `row` of `left` and `right` holds the same value, or NULL in both.
fn same(left: &ArrayRef, right: &ArrayRef, row: usize) -> bool {
    left.slice(row, 1).to_data() == right.slice(row, 1).to_data()
}

#[cfg(test)]
mod tests {
    use arrow::array::TimestampMillisecondArray;
    use arrow::datatypes::TimeUnit;

    use super::{Arc, ArrayRef, DataType, Field, RecordBatch, Schema, conform};

    /// An instant counted in another unit is not the same number.
    #[test]
    fn mg_req_0180_an_instant_keeps_its_unit() {
        let millis = TimestampMillisecondArray::from(vec![1_700_000_000_000]).with_timezone("UTC");
        let millis: ArrayRef = Arc::new(millis);
        let batch = RecordBatch::try_from_iter([("at", millis)]).unwrap();
        let micros = DataType::Timestamp(TimeUnit::Microsecond, Some("Europe/Madrid".into()));
        let declared = Arc::new(Schema::new(vec![Field::new("at", micros, true)]));
        let error = conform("events", &batch, &declared).unwrap_err();
        assert_eq!(error.code(), Some("MG-0101"), "{error}");
    }
}
