//! The Arrow side of a file table: the raw schema with `_source_file` and `_source_row`
//! (MG-REQ-0457), and the DuckDB types it holds (MG-REQ-0456).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray, new_null_array};
use arrow::compute::{cast, concat_batches};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef, TimeUnit};
use arrow::error::ArrowError;
use mergus_ports::{DatabaseConnection, PortError, quote_identifier};
use mergus_source::sql_type;

use crate::raw_rows::{METADATA, Metadata, raw_schema, with_metadata};

/// The columns of a file table after its source columns: the file's relative path and the
/// record's position in it, from 1 (MG-REQ-0457).
pub(crate) const FILE_COLUMNS: [&str; 2] = ["_source_file", "_source_row"];

/// The raw columns of a table: each raw name with its DuckDB type, in order.
pub(crate) type RawTypes = Vec<(String, String)>;

/// The Arrow schema of the source columns `types`, as DuckDB gives them, followed by
/// `_source_file` and `_source_row`.
pub(crate) fn source_schema(
    connection: &mut dyn DatabaseConnection,
    types: &RawTypes,
) -> Result<SchemaRef, PortError> {
    let mut fields: Vec<Field> = Vec::new();
    if !types.is_empty() {
        let mut columns = Vec::new();
        for (name, data_type) in types {
            let data_type = sql_type(data_type)
                .ok_or_else(|| PortError::Refused(format!("`{data_type}` is not a DuckDB type")))?;
            columns.push(format!(
                "CAST(NULL AS {data_type}) AS {}",
                quote_identifier(name)
            ));
        }
        // sql: identifiers quoted by quote_identifier; types checked by sql_type
        let sql = format!("SELECT {}", columns.join(", "));
        let batches = connection.query_arrow(&sql, &[])?;
        let batch = batches
            .first()
            .ok_or_else(|| PortError::Failed("DuckDB gave no schema".to_owned()))?;
        fields.extend(
            batch
                .schema()
                .fields()
                .iter()
                .map(|field| field.as_ref().clone().with_nullable(true)),
        );
    }
    fields.push(Field::new(FILE_COLUMNS[0], DataType::Utf8, false));
    fields.push(Field::new(FILE_COLUMNS[1], DataType::Int64, false));
    Ok(Arc::new(Schema::new(fields)))
}

/// The rows of one file in raw: `batches` with the hive columns `hive` added, conformed to
/// `source` (a raw column the file lacks is NULL), then `_source_file`, `_source_row` and
/// the metadata columns.
pub(crate) fn file_rows(
    batches: &[RecordBatch],
    hive: &[(String, String)],
    source: &SchemaRef,
    path: &str,
    metadata: &Metadata,
) -> Result<RecordBatch, ArrowError> {
    let schema = raw_schema(source);
    let rows: usize = batches.iter().map(RecordBatch::num_rows).sum();
    let mut columns: Vec<ArrayRef> = Vec::new();
    for field in source.fields().iter().take(source.fields().len() - 2) {
        let pieces: Vec<ArrayRef> = batches
            .iter()
            .map(|batch| match batch.column_by_name(field.name()) {
                Some(column) => cast(column, field.data_type()),
                None => match hive.iter().find(|(name, _)| name == field.name()) {
                    Some((_, value)) => cast(
                        &(Arc::new(StringArray::from(vec![value.as_str(); batch.num_rows()]))
                            as ArrayRef),
                        field.data_type(),
                    ),
                    None => Ok(new_null_array(field.data_type(), batch.num_rows())),
                },
            })
            .collect::<Result<_, _>>()?;
        let pieces: Vec<&dyn arrow::array::Array> = pieces.iter().map(AsRef::as_ref).collect();
        columns.push(match pieces.is_empty() {
            true => new_null_array(field.data_type(), 0),
            false => arrow::compute::concat(&pieces)?,
        });
    }
    columns.push(Arc::new(StringArray::from(vec![path; rows])));
    let positions = (1..=i64::try_from(rows).unwrap_or(i64::MAX)).collect::<Vec<_>>();
    columns.push(Arc::new(Int64Array::from(positions)));
    let batch = RecordBatch::try_new(Arc::clone(source), columns)?;
    with_metadata(&batch, source.fields().len(), &schema, metadata, false)
}

/// The raw columns held by the rows `history` of `__changes`: their names and DuckDB types,
/// without `_source_file`, `_source_row` and the metadata columns (MG-REQ-0456.3).
pub(crate) fn held_types(history: &RecordBatch) -> Result<RawTypes, ArrowError> {
    let mut types = Vec::new();
    for field in history.schema().fields() {
        let name = field.name().as_str();
        if METADATA.contains(&name) || FILE_COLUMNS.contains(&name) {
            continue;
        }
        let data_type = duckdb_type(field.data_type()).ok_or_else(|| {
            ArrowError::SchemaError(format!(
                "raw column `{name}` has the type {} that Mergus cannot name in DuckDB",
                field.data_type()
            ))
        })?;
        types.push((name.to_owned(), data_type));
    }
    Ok(types)
}

/// `batches`, possibly of several schemas, as one batch of `schema`: columns found by name
/// and cast, missing ones NULL.
pub(crate) fn widened(
    batches: &[RecordBatch],
    schema: &SchemaRef,
) -> Result<RecordBatch, ArrowError> {
    let mut conformed = Vec::new();
    for batch in batches {
        let mut columns = Vec::new();
        for field in schema.fields() {
            columns.push(match batch.column_by_name(field.name()) {
                Some(column) => cast(column, field.data_type())?,
                None => new_null_array(field.data_type(), batch.num_rows()),
            });
        }
        conformed.push(RecordBatch::try_new(Arc::clone(schema), columns)?);
    }
    concat_batches(schema, &conformed)
}

/// The DuckDB type of the Arrow type DuckDB gives it, for the types raw holds.
pub(crate) fn duckdb_type(data_type: &DataType) -> Option<String> {
    Some(match data_type {
        DataType::Boolean => "BOOLEAN".to_owned(),
        DataType::Int8 => "TINYINT".to_owned(),
        DataType::Int16 => "SMALLINT".to_owned(),
        DataType::Int32 => "INTEGER".to_owned(),
        DataType::Int64 => "BIGINT".to_owned(),
        DataType::UInt8 => "UTINYINT".to_owned(),
        DataType::UInt16 => "USMALLINT".to_owned(),
        DataType::UInt32 => "UINTEGER".to_owned(),
        DataType::UInt64 => "UBIGINT".to_owned(),
        DataType::Float32 => "FLOAT".to_owned(),
        DataType::Float64 => "DOUBLE".to_owned(),
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => "VARCHAR".to_owned(),
        DataType::Binary | DataType::LargeBinary | DataType::BinaryView => "BLOB".to_owned(),
        DataType::Date32 => "DATE".to_owned(),
        DataType::Time64(_) => "TIME".to_owned(),
        DataType::Timestamp(unit, zone) => timestamp(*unit, zone.is_some()),
        DataType::Decimal128(precision, scale) => format!("DECIMAL({precision},{scale})"),
        DataType::Interval(_) => "INTERVAL".to_owned(),
        DataType::List(item) | DataType::LargeList(item) => {
            format!("{}[]", duckdb_type(item.data_type())?)
        }
        DataType::Struct(fields) => {
            let mut members = Vec::new();
            for field in fields {
                members.push(format!(
                    "{} {}",
                    quote_identifier(field.name()),
                    duckdb_type(field.data_type())?
                ));
            }
            format!("STRUCT({})", members.join(", "))
        }
        _ => return None,
    })
}

/// The DuckDB timestamp type of `unit`, with a time zone or not.
fn timestamp(unit: TimeUnit, zoned: bool) -> String {
    match (unit, zoned) {
        (_, true) => "TIMESTAMP WITH TIME ZONE",
        (TimeUnit::Second, false) => "TIMESTAMP_S",
        (TimeUnit::Millisecond, false) => "TIMESTAMP_MS",
        (TimeUnit::Microsecond, false) => "TIMESTAMP",
        (TimeUnit::Nanosecond, false) => "TIMESTAMP_NS",
    }
    .to_owned()
}
