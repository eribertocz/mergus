//! Exact values: a table reaches DuckDB, and leaves it, in the types its schema declares, or
//! the step fails (MG-REQ-0180).

use mergus_contracts::{Text, text};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, make_array};
use arrow::compute::{CastOptions, cast_with_options};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::record_batch::RecordBatch;
use mergus_ports::SqlText;
use mergus_ports::types;

use crate::EngineError;

/// The type DuckDB describes for the column that holds every value of `field` exactly, which is
/// what a result carried from one segment to another needs (MG-REQ-0604).
///
/// # Errors
///
/// Fails with why DuckDB has none.
pub fn duckdb_type(field: &Field) -> Result<SqlText, Text> {
    types::duckdb_type(field).ok_or_else(|| {
        text!(
            "engine-duckdb-no-exact-type",
            data_type = field.data_type().to_string()
        )
    })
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
        duckdb_type(field).map_err(fail)?;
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
    let unlike = |key: &'static str| {
        let text = Text::new(key).with("source", source.to_string());
        text.with("target", target.to_string())
    };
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
            _ => Err(unlike("engine-duckdb-loses-zone")),
        };
    }
    let options = CastOptions {
        safe: true,
        ..CastOptions::default()
    };
    let cast = |array: &ArrayRef, to: &DataType| {
        cast_with_options(array, to, &options).map_err(|_| unlike("engine-duckdb-not-exact"))
    };
    let converted = cast(column, target)?;
    // The same values: only the names Arrow gives to the parts differ.
    if target.is_nested() && alike(source, target) {
        return Ok(converted);
    }
    let back = cast(&converted, source)?;
    for row in 0..column.len() {
        let lost = converted.is_null(row) && !column.is_null(row);
        if lost || !same(column, &back, row) {
            return Err(unlike("engine-duckdb-row-not-exact").with("row", row));
        }
    }
    Ok(converted)
}

/// Whether `source` and `target` differ only in the names of the elements of a list or of the
/// entries of a map, and in what else Arrow says of the parts of a value.
fn alike(source: &DataType, target: &DataType) -> bool {
    let part = |source: &Field, target: &Field| alike(source.data_type(), target.data_type());
    match (source, target) {
        (DataType::List(source), DataType::List(target)) => part(source, target),
        (DataType::Struct(source), DataType::Struct(target)) => {
            let mut parts = source.iter().zip(target);
            source.len() == target.len()
                && parts
                    .all(|(source, target)| source.name() == target.name() && part(source, target))
        }
        (DataType::Map(source, _), DataType::Map(target, _)) => {
            match (source.data_type(), target.data_type()) {
                (DataType::Struct(source), DataType::Struct(target)) => {
                    let mut parts = source.iter().zip(target);
                    parts.all(|(source, target)| part(source, target))
                }
                _ => false,
            }
        }
        _ => source == target,
    }
}

/// Returns whether row `row` of `left` and `right` holds the same value, or NULL in both.
fn same(left: &ArrayRef, right: &ArrayRef, row: usize) -> bool {
    left.slice(row, 1).to_data() == right.slice(row, 1).to_data()
}

#[cfg(test)]
mod tests {
    use arrow::array::{ListArray, TimestampMillisecondArray};
    use arrow::datatypes::{Int64Type, TimeUnit};

    use super::{Arc, ArrayRef, DataType, Field, RecordBatch, Schema, alike, conform};

    /// Two structures are alike when each part has its name and its type in both.
    #[test]
    fn mg_req_0604_4_a_structure_is_alike_only_with_its_own_parts() {
        let of = |parts: &[(&str, DataType)]| {
            let parts = parts.iter();
            let parts = parts.map(|(name, kind)| Field::new(*name, kind.clone(), true));
            DataType::Struct(parts.collect())
        };
        let list = |name: &str| DataType::List(Arc::new(Field::new(name, DataType::Int8, true)));
        let one = of(&[("a", list("item"))]);
        assert!(alike(&one, &of(&[("a", list("element"))])));
        let map = |key: &str, value: DataType| {
            let pair = of(&[(key, DataType::Utf8), ("value", value)]);
            DataType::Map(Arc::new(Field::new("entries", pair, false)), false)
        };
        let ids = map("key", DataType::Int8);
        assert!(alike(&ids, &map("keys", DataType::Int8)));
        assert!(!alike(&ids, &map("key", DataType::Int16)));
        for other in [
            of(&[("b", list("item"))]),
            of(&[("a", DataType::Int8)]),
            of(&[("a", list("item")), ("b", DataType::Int8)]),
            of(&[]),
            list("item"),
        ] {
            assert!(!alike(&one, &other), "{other}");
        }
    }

    /// A list whose values do not fit in those of the other is not converted.
    #[test]
    fn mg_req_0180_a_list_is_converted_only_with_all_its_values() {
        let list = |values: Vec<Option<i64>>| {
            ListArray::from_iter_primitive::<Int64Type, _, _>([Some(values)])
        };
        let of = |name: &str, kind| DataType::List(Arc::new(Field::new(name, kind, true)));
        let done = |values, kind| {
            let values: ArrayRef = Arc::new(list(values));
            let batch = RecordBatch::try_from_iter([("ids", values)]).unwrap();
            let declared = Schema::new(vec![Field::new("ids", kind, true)]);
            conform("events", &batch, &Arc::new(declared))
        };
        assert!(done(vec![Some(300), None], of("element", DataType::Int64)).is_ok());
        assert!(done(vec![Some(3), None], of("item", DataType::Int8)).is_ok());
        let error = done(vec![Some(300)], of("item", DataType::Int8)).unwrap_err();
        assert_eq!(error.code(), Some("MG-0101"), "{error}");
    }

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
