//! What goes through the pipes of the child: frames, and the Arrow streams some of them hold.
//! `child.py` says what each frame is. What the child sends is data of the user's code: a frame
//! that cannot be read is an error, never a panic (MG-REQ-0158).

use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::buffer::Buffer;
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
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

/// The schema and the batches of the Arrow stream `body`, with no dictionary: each stream of a
/// column has its own, and the file of the result can have only one.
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
                    plain => cast(column, plain),
                })
                .collect::<Result<_, _>>()?;
            RecordBatch::try_new(schema.clone(), columns)
        })
        .collect::<Result<_, _>>()?;
    Ok((schema, batches))
}

/// `schema` with the values of each dictionary instead of the dictionary.
fn plain_schema(schema: &Schema) -> Schema {
    let fields: Vec<_> = schema.fields().iter().map(plain_field).collect();
    Schema::new_with_metadata(fields, schema.metadata().clone())
}

/// `field` with the values of each dictionary instead of the dictionary.
fn plain_field(field: &Arc<Field>) -> Arc<Field> {
    let data_type = match field.data_type() {
        DataType::Dictionary(_, values) => values.as_ref().clone(),
        DataType::List(item) => DataType::List(plain_field(item)),
        DataType::LargeList(item) => DataType::LargeList(plain_field(item)),
        DataType::FixedSizeList(item, size) => DataType::FixedSizeList(plain_field(item), *size),
        DataType::Struct(fields) => DataType::Struct(fields.iter().map(plain_field).collect()),
        _ => return field.clone(),
    };
    Arc::new(field.as_ref().clone().with_data_type(data_type))
}
