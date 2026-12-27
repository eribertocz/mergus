//! The Arrow side of a file table: the raw schema with `_source_file` and `_source_row`
//! (MG-REQ-0457), and the DuckDB types it holds (MG-REQ-0456).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray, new_null_array};
use arrow::compute::{cast, concat_batches};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef, TimeUnit};
use arrow::error::ArrowError;
use mergus_ports::{
    DatabaseConnection, PortError, SqlText, message, quote_identifier, quote_integer, sql,
};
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
                .ok_or_else(|| PortError::Failed(message!("load-not-a-type", data_type)))?;
            columns.push(sql!(
                "CAST(NULL AS {data_type}) AS {name}",
                data_type,
                name = quote_identifier(name)
            ));
        }
        let sql = sql!(
            "SELECT {columns}",
            columns = SqlText::join(columns, &sql!(", "))
        );
        let batches = connection.query_arrow(&sql, &[])?;
        let batch = batches
            .first()
            .ok_or_else(|| PortError::Failed(message!("load-no-duckdb-schema")))?;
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
    columns.push(positions(batches, rows)?);
    let batch = RecordBatch::try_new(Arc::clone(source), columns)?;
    with_metadata(&batch, source.fields().len(), &schema, metadata, false)
}

/// The position of each of the `rows` of a file: that of the record, from 1, or the number that
/// Excel shows for the row, which the batches of a workbook hold (MG-REQ-0462.2).
fn positions(batches: &[RecordBatch], rows: usize) -> Result<ArrayRef, ArrowError> {
    let numbers: Option<Vec<&dyn arrow::array::Array>> = batches
        .iter()
        .map(|batch| batch.column_by_name(FILE_COLUMNS[1]).map(AsRef::as_ref))
        .collect();
    match numbers.filter(|numbers| !numbers.is_empty()) {
        Some(numbers) => arrow::compute::concat(&numbers),
        None => Ok(Arc::new(Int64Array::from_iter_values(
            1..=i64::try_from(rows).unwrap_or(i64::MAX),
        ))),
    }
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
        types.push((name.to_owned(), data_type.into()));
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
pub(crate) fn duckdb_type(data_type: &DataType) -> Option<SqlText> {
    Some(match data_type {
        DataType::Boolean => sql!("BOOLEAN"),
        DataType::Int8 => sql!("TINYINT"),
        DataType::Int16 => sql!("SMALLINT"),
        DataType::Int32 => sql!("INTEGER"),
        DataType::Int64 => sql!("BIGINT"),
        DataType::UInt8 => sql!("UTINYINT"),
        DataType::UInt16 => sql!("USMALLINT"),
        DataType::UInt32 => sql!("UINTEGER"),
        DataType::UInt64 => sql!("UBIGINT"),
        DataType::Float32 => sql!("FLOAT"),
        DataType::Float64 => sql!("DOUBLE"),
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => sql!("VARCHAR"),
        DataType::Binary | DataType::LargeBinary | DataType::BinaryView => sql!("BLOB"),
        DataType::Date32 => sql!("DATE"),
        DataType::Time64(_) => sql!("TIME"),
        DataType::Timestamp(unit, zone) => timestamp(*unit, zone.is_some()),
        DataType::Decimal128(precision, scale) => sql!(
            "DECIMAL({precision},{scale})",
            precision = quote_integer(usize::from(*precision)),
            scale = quote_integer(usize::try_from(*scale).ok()?)
        ),
        DataType::Interval(_) => sql!("INTERVAL"),
        DataType::List(item) | DataType::LargeList(item) => {
            sql!("{item}[]", item = duckdb_type(item.data_type())?)
        }
        DataType::Struct(fields) => {
            let mut members = Vec::new();
            for field in fields {
                members.push(sql!(
                    "{name} {member}",
                    name = quote_identifier(field.name()),
                    member = duckdb_type(field.data_type())?
                ));
            }
            sql!(
                "STRUCT({members})",
                members = SqlText::join(members, &sql!(", "))
            )
        }
        _ => return None,
    })
}

/// The DuckDB timestamp type of `unit`, with a time zone or not.
fn timestamp(unit: TimeUnit, zoned: bool) -> SqlText {
    match (unit, zoned) {
        (_, true) => sql!("TIMESTAMP WITH TIME ZONE"),
        (TimeUnit::Second, false) => sql!("TIMESTAMP_S"),
        (TimeUnit::Millisecond, false) => sql!("TIMESTAMP_MS"),
        (TimeUnit::Microsecond, false) => sql!("TIMESTAMP"),
        (TimeUnit::Nanosecond, false) => sql!("TIMESTAMP_NS"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use arrow::datatypes::{DataType, Field};
    use mergus_ports::real::RealDatabase;
    use mergus_ports::{Database, DatabaseLocation, SqlText, sql};

    use super::duckdb_type;

    /// Each type DuckDB can give raw is named as DuckDB names it, so that a column read back
    /// from raw keeps its type (MG-REQ-0456.3).
    #[test]
    fn mg_req_0456_3_every_type_is_named_as_duckdb_names_it() {
        let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/file-rows");
        let database = RealDatabase::new(&cache);
        let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
        let types = [
            sql!("BOOLEAN"),
            sql!("TINYINT"),
            sql!("SMALLINT"),
            sql!("INTEGER"),
            sql!("BIGINT"),
            sql!("UTINYINT"),
            sql!("USMALLINT"),
            sql!("UINTEGER"),
            sql!("UBIGINT"),
            sql!("FLOAT"),
            sql!("DOUBLE"),
            sql!("VARCHAR"),
            sql!("BLOB"),
            sql!("DATE"),
            sql!("TIME"),
            sql!("INTERVAL"),
            sql!("TIMESTAMP WITH TIME ZONE"),
            sql!("TIMESTAMP_S"),
            sql!("TIMESTAMP_MS"),
            sql!("TIMESTAMP"),
            sql!("TIMESTAMP_NS"),
            sql!("DECIMAL(18,3)"),
            sql!("INTEGER[]"),
            sql!("STRUCT(\"a b\" INTEGER, \"c\" VARCHAR[])"),
        ];
        for data_type in types {
            let query = sql!("SELECT CAST(NULL AS {data_type}) AS c", data_type);
            let rows = connection.query_arrow(&query, &[]).unwrap();
            let named = duckdb_type(rows[0].schema().field(0).data_type());
            assert_eq!(named, Some(data_type));
        }
        assert_eq!(duckdb_type(&DataType::Null), None);
        let unnamed = Field::new("item", DataType::Null, true);
        assert_eq!(duckdb_type(&DataType::List(unnamed.into())), None);
        assert_eq!(duckdb_type(&DataType::Decimal128(10, -2)), None::<SqlText>);
    }
}
