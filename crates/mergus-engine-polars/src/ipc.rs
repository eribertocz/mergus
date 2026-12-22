//! Arrow IPC files of a step's working directory, written and read one batch at a time
//! through the streaming `FileSystem` methods `create` and `open`.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::ipc::reader::{FileReader, read_footer_length};
use arrow::ipc::writer::FileWriter;
use arrow::ipc::{Block, root_as_footer};
use mergus_ports::FileSystem;

use crate::PolarsError;

/// The bytes after the footer: its length and the mark of the format.
const TRAILER: u64 = 10;
/// The bytes before the metadata of a block, which its length counts: a mark and a length.
const PREFIX: u64 = 8;

/// Writes `batches` of `schema` as the Arrow IPC file `path`.
pub(crate) fn write(
    files: &dyn FileSystem,
    path: &Path,
    schema: &SchemaRef,
    batches: &[RecordBatch],
) -> Result<(), PolarsError> {
    let stream = files.create(path)?;
    let mut writer = FileWriter::try_new(stream, schema).map_err(|error| boundary(path, &error))?;
    for batch in batches {
        writer
            .write(batch)
            .map_err(|error| boundary(path, &error))?;
    }
    writer.finish().map_err(|error| boundary(path, &error))?;
    let mut stream = writer
        .into_inner()
        .map_err(|error| boundary(path, &error))?;
    stream.flush().map_err(|error| boundary(path, &error))
}

/// Reads the schema and the batches of the Arrow IPC file `path`.
pub(crate) fn read(
    files: &dyn FileSystem,
    path: &Path,
) -> Result<(SchemaRef, Vec<RecordBatch>), PolarsError> {
    let mut stream = files.open(path)?;
    check_blocks(&mut stream).map_err(|error| boundary(path, &error))?;
    let reader = FileReader::try_new(stream, None).map_err(|error| boundary(path, &error))?;
    let schema = reader.schema();
    let batches = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| boundary(path, &error))?;
    Ok((schema, batches))
}

/// Checks that every block the footer of the file `stream` names is inside the file.
/// `FileReader` trusts these numbers, and panics on some that no sound file has.
fn check_blocks(stream: &mut (impl Read + Seek)) -> Result<(), ArrowError> {
    let size = stream.seek(SeekFrom::End(0))?;
    let outside = |what: &str| ArrowError::ParseError(format!("{what} is outside the file"));
    let end = size
        .checked_sub(TRAILER)
        .ok_or_else(|| outside("the end of the footer"))?;
    stream.seek(SeekFrom::Start(end))?;
    let mut trailer = [0; 10];
    stream.read_exact(&mut trailer)?;
    let length = read_footer_length(trailer)?;
    let start = u64::try_from(length)
        .ok()
        .and_then(|length| end.checked_sub(length))
        .ok_or_else(|| outside("the footer"))?;
    stream.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes)?;
    let footer = root_as_footer(&bytes)
        .map_err(|error| ArrowError::ParseError(format!("the footer is not valid: {error}")))?;
    let blocks = [footer.dictionaries(), footer.recordBatches()];
    if blocks
        .into_iter()
        .flatten()
        .flatten()
        .all(|block| is_inside(block, size))
    {
        Ok(())
    } else {
        Err(outside("a block of the footer"))
    }
}

/// Whether `block` has room for its prefix and ends within the `size` bytes of its file.
fn is_inside(block: &Block, size: u64) -> bool {
    let (Ok(offset), Ok(metadata), Ok(body)) = (
        u64::try_from(block.offset()),
        u64::try_from(block.metaDataLength()),
        u64::try_from(block.bodyLength()),
    ) else {
        return false;
    };
    let end = offset
        .checked_add(metadata)
        .and_then(|end| end.checked_add(body));
    metadata >= PREFIX && end.is_some_and(|end| end <= size)
}

/// The error of a file that cannot be encoded or decoded.
fn boundary(path: &Path, error: &dyn std::fmt::Display) -> PolarsError {
    PolarsError::Boundary {
        path: path.display().to_string(),
        reason: error.to_string(),
    }
}
