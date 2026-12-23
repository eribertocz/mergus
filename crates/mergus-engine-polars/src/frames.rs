//! What goes through the pipes of the child: frames, and the Arrow streams some of them hold.
//! `child.py` says what each frame is. What the child sends is data of the user's code: a frame
//! that cannot be read is an error, never a panic (MG-REQ-0158).

use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, AsArray, RecordBatch};
use arrow::buffer::Buffer;
use arrow::compute::{CastOptions, cast_with_options};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef, Time64NanosecondType, TimeUnit};
use arrow::error::ArrowError;
use arrow::ipc::reader::StreamDecoder;
use arrow::ipc::writer::StreamWriter;

/// Writes the frame `kind` with `body`.
pub(crate) fn send(output: &mut dyn Write, kind: u8, body: &[u8]) -> io::Result<()> {
    let length = u64::try_from(body.len()).map_err(io::Error::other)?;
    output.write_all(&[kind])?;
    output.write_all(&length.to_le_bytes())?;
    output.write_all(body)
}

/// Reads the next frame, its kind and its body; `None` when the child ended before its last
/// byte.
pub(crate) fn receive(input: &mut dyn Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut kind = [0];
    let mut length = [0; 8];
    for part in [&mut kind[..], &mut length[..]] {
        match input.read_exact(part) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    let length = u64::from_le_bytes(length);
    // The length is the child's word: memory is taken only for the bytes that arrive.
    let mut body = Vec::new();
    let read = input.take(length).read_to_end(&mut body)?;
    let whole = u64::try_from(read).is_ok_and(|read| read == length);
    let [kind] = kind;
    Ok(whole.then_some((kind, body)))
}

/// The Arrow stream of `batch`, or of `schema` alone.
pub(crate) fn encode(schema: &Schema, batch: Option<&RecordBatch>) -> Result<Vec<u8>, ArrowError> {
    let mut writer = StreamWriter::try_new(Vec::new(), schema)?;
    if let Some(batch) = batch {
        writer.write(batch)?;
    }
    writer.finish()?;
    writer.into_inner()
}

/// The schema and the batches of the Arrow stream `body`, each column in its [`plain`] type:
/// the one a run carries its values in (MG-REQ-0604). A value the plain type does not hold
/// exactly, such as a time with nanoseconds, is an error.
pub(crate) fn decode(body: Vec<u8>) -> Result<(SchemaRef, Vec<RecordBatch>), ArrowError> {
    let mut decoder = StreamDecoder::new();
    let mut buffer = Buffer::from_vec(body);
    let mut batches = Vec::new();
    while !buffer.is_empty() {
        batches.extend(decoder.decode(&mut buffer)?);
    }
    decoder.finish()?;
    let schema = decoder
        .schema()
        .ok_or_else(|| ArrowError::IpcError("the stream has no schema".to_owned()))?;
    let schema = Arc::new(plain_schema(&schema));
    let batches = batches
        .iter()
        .map(|batch| {
            let columns = batch
                .columns()
                .iter()
                .zip(schema.fields())
                .map(|(column, field)| match field.data_type() {
                    kept if kept == column.data_type() => Ok(column.clone()),
                    plain => exact(column, plain),
                })
                .collect::<Result<_, _>>()?;
            RecordBatch::try_new(schema.clone(), columns)
        })
        .collect::<Result<_, _>>()?;
    Ok((schema, batches))
}

/// `column` in the type `plain`, every value the same one.
fn exact(column: &ArrayRef, plain: &DataType) -> Result<ArrayRef, ArrowError> {
    let options = CastOptions {
        safe: false,
        ..CastOptions::default()
    };
    let converted = cast_with_options(column, plain, &options)?;
    if let Some(times) = column.as_primitive_opt::<Time64NanosecondType>()
        && times
            .values()
            .iter()
            .zip(0..)
            .any(|(time, row)| times.is_valid(row) && time % NANOS_PER_MICRO != 0)
    {
        return Err(ArrowError::CastError(
            "a time of the result has nanoseconds, which no run carries: use \
             `dt.truncate(\"1us\")` or `cast(pl.String)`"
                .to_owned(),
        ));
    }
    Ok(converted)
}

/// The nanoseconds of a microsecond.
const NANOS_PER_MICRO: i64 = 1_000;

/// `schema` with each column in its plain type.
fn plain_schema(schema: &Schema) -> Schema {
    let fields: Vec<_> = schema.fields().iter().map(plain_field).collect();
    Schema::new_with_metadata(fields, schema.metadata().clone())
}

/// `field` in its plain type.
fn plain_field(field: &Arc<Field>) -> Arc<Field> {
    let data_type = plain(field.data_type());
    if data_type == *field.data_type() {
        return field.clone();
    }
    Arc::new(field.as_ref().clone().with_data_type(data_type))
}

/// The type a run carries the values of `data_type` in: the values of a dictionary, since each
/// stream of a column has its own and the file of the result can have only one; text and
/// bytes in their one form; a time in microseconds; a column with no value as integers, as an
/// untyped `NULL`; and an instant with a time zone in microseconds, unless it has nanoseconds,
/// since DuckDB has no other.
fn plain(data_type: &DataType) -> DataType {
    match data_type {
        DataType::Dictionary(_, values) => plain(values),
        DataType::Utf8View | DataType::LargeUtf8 => DataType::Utf8,
        DataType::BinaryView | DataType::LargeBinary => DataType::Binary,
        DataType::Time64(TimeUnit::Nanosecond) => DataType::Time64(TimeUnit::Microsecond),
        DataType::Null => DataType::Int32,
        DataType::Timestamp(TimeUnit::Second | TimeUnit::Millisecond, zone @ Some(_)) => {
            DataType::Timestamp(TimeUnit::Microsecond, zone.clone())
        }
        DataType::List(item) => DataType::List(plain_field(item)),
        DataType::LargeList(item) => DataType::LargeList(plain_field(item)),
        DataType::FixedSizeList(item, size) => DataType::FixedSizeList(plain_field(item), *size),
        DataType::Struct(fields) => DataType::Struct(fields.iter().map(plain_field).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests;
