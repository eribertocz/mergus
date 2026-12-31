//! The types that DuckDB has and Arrow writes as text, `JSON` and `UUID` (MG-REQ-0604.4): the rows
//! DuckDB gives do not say them, and the description of the table does. What is read keeps them, so
//! that a table written again from its own rows has the types it had.

use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, FieldRef, Fields, Schema, SchemaRef};
use arrow::error::ArrowError;

/// Whether a column of `schema` holds text, at any depth: only that one can be of another type.
pub(crate) fn has_text(schema: &Schema) -> bool {
    schema.fields().iter().any(|field| text(field.data_type()))
}

fn text(data_type: &DataType) -> bool {
    match data_type {
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => true,
        DataType::List(inside) | DataType::Map(inside, _) => text(inside.data_type()),
        DataType::Struct(fields) => fields.iter().any(|field| text(field.data_type())),
        _ => false,
    }
}

/// `given`, the columns as DuckDB gives them, each with the type that `described` says of it. The
/// names that Arrow gives to the parts of a column stay.
pub(crate) fn typed(given: &Schema, described: &Schema) -> SchemaRef {
    Arc::new(Schema::new(all(given.fields(), described.fields())))
}

fn all(given: &Fields, described: &Fields) -> Fields {
    let pairs = given.iter().zip(described);
    pairs
        .map(|(given, described)| one(given, described))
        .collect()
}

fn one(given: &Field, described: &Field) -> FieldRef {
    let data_type = match (given.data_type(), described.data_type()) {
        (DataType::List(given), DataType::List(described)) => DataType::List(one(given, described)),
        (DataType::Map(given, sorted), DataType::Map(described, _)) => {
            DataType::Map(one(given, described), *sorted)
        }
        (DataType::Struct(given), DataType::Struct(described)) => {
            DataType::Struct(all(given, described))
        }
        (given, _) => given.clone(),
    };
    let held = described.metadata().clone();
    Arc::new(given.clone().with_data_type(data_type).with_metadata(held))
}

/// `batch` with the types of `schema`, its own columns as [`typed`] gives them.
///
/// # Errors
///
/// Fails when a column is not one of `schema`.
pub(crate) fn with_types(
    batch: RecordBatch,
    schema: &SchemaRef,
) -> Result<RecordBatch, ArrowError> {
    if batch.schema_ref() == schema {
        return Ok(batch);
    }
    let columns = batch.columns().iter().zip(schema.fields());
    let columns = columns.map(|(column, field)| cast(column, field.data_type()));
    RecordBatch::try_new(Arc::clone(schema), columns.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::{DataType, Field, Schema, has_text};
    use std::sync::Arc;

    /// Whether the table of one column of the type `data_type` holds text.
    fn holds(data_type: DataType) -> bool {
        has_text(&Schema::new(vec![Field::new("a", data_type, true)]))
    }

    #[test]
    fn mg_req_0604_4_text_is_found_at_any_depth() {
        for (inside, is_text) in [(DataType::Utf8, true), (DataType::Int64, false)] {
            let field = |name: &str| Arc::new(Field::new(name, inside.clone(), true));
            let id = Arc::new(Field::new("id", DataType::Int32, false));
            let parts = DataType::Struct(vec![id, field("own")].into());
            let entries = Arc::new(Field::new("entries", parts.clone(), false));
            assert_eq!(holds(inside.clone()), is_text);
            assert_eq!(holds(DataType::List(field("item"))), is_text);
            assert_eq!(holds(parts), is_text);
            assert_eq!(holds(DataType::Map(entries, false)), is_text);
        }
    }
}
