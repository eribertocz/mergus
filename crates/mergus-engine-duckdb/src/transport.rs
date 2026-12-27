//! How a boundary between two segments carries its rows (MG-REQ-0633).

use std::io::Write;
use std::path::{Path, PathBuf};

use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use arrow::record_batch::RecordBatch;
use mergus_ports::{FileSystem, Operation, Place, PortError, PortName, SeekRead};

use crate::EngineError;

/// The memory budget of one boundary: 1 GiB of Arrow. It holds until the `[resources]`
/// section of the project sets it.
pub const MEMORY_BUDGET: u64 = 1 << 30;

/// How a boundary carries its rows. The plan records it (MG-REQ-0704); execution only applies
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transport {
    /// An Arrow IPC file in the run's work directory, read as Arrow.
    SharedMemory,
    /// A Parquet file in the work zone, read lazily.
    Parquet,
}

impl Transport {
    /// Returns the transport of a boundary of `arrow_bytes` bytes of Arrow: shared memory
    /// when it fits `budget`, such as [`MEMORY_BUDGET`], Parquet otherwise.
    #[must_use]
    pub const fn for_size(arrow_bytes: u64, budget: u64) -> Self {
        if arrow_bytes <= budget {
            Self::SharedMemory
        } else {
            Self::Parquet
        }
    }
}

/// A boundary file: where the rows of one segment are left for the next.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Boundary {
    /// How the file carries its rows.
    pub transport: Transport,
    /// The file: in the run's work directory for [`Transport::SharedMemory`], in the work
    /// zone for [`Transport::Parquet`].
    pub path: PathBuf,
}

/// An Arrow IPC file being written one batch at a time through a stream of the file system.
pub(crate) struct ArrowSink {
    path: PathBuf,
    writer: FileWriter<Box<dyn Write + Send>>,
}

impl ArrowSink {
    /// Creates the Arrow IPC file at `path` for batches of `schema`.
    pub(crate) fn create(
        files: &dyn FileSystem,
        path: &Path,
        schema: &SchemaRef,
    ) -> Result<Self, EngineError> {
        let stream = files.create(path)?;
        let writer =
            FileWriter::try_new(stream, schema).map_err(|error| unwritten(path, &error))?;
        Ok(Self {
            path: path.to_path_buf(),
            writer,
        })
    }

    /// Writes `batch` to the file.
    pub(crate) fn write(&mut self, batch: &RecordBatch) -> Result<(), EngineError> {
        let path = &self.path;
        self.writer
            .write(batch)
            .map_err(|error| unwritten(path, &error))
    }

    /// Ends the file and flushes it.
    pub(crate) fn finish(mut self) -> Result<(), EngineError> {
        let path = self.path.clone();
        let fail = |error: ArrowError| unwritten(&path, &error);
        self.writer.finish().map_err(fail)?;
        let mut stream = self.writer.into_inner().map_err(fail)?;
        stream
            .flush()
            .map_err(|error| failed(&path, place(Operation::Write, &path).io(&error)))
    }
}

/// Opens the Arrow IPC file at `path` as a reader that decodes one batch at a time through a
/// stream of the file system, so that the file is never held whole in memory.
pub(crate) fn open_arrow(
    files: &dyn FileSystem,
    path: &Path,
) -> Result<FileReader<Box<dyn SeekRead>>, EngineError> {
    let stream = files.open(path)?;
    FileReader::try_new(stream, None).map_err(|error| unreadable(path, &error))
}

/// The place of `operation` on the boundary file at `path`.
pub(crate) fn place(operation: Operation, path: &Path) -> Place {
    Place::new(PortName::FileSystem, operation, path.display().to_string())
}

/// The error of the boundary file at `path`, which cannot be read.
pub(crate) fn unreadable(path: &Path, error: &ArrowError) -> EngineError {
    failed(path, place(Operation::Read, path).decoding(error))
}

/// The error of the boundary file at `path`, which cannot be written.
fn unwritten(path: &Path, error: &ArrowError) -> EngineError {
    failed(path, place(Operation::Write, path).encoding(error))
}

/// The error of the boundary file at `path`, whose port error is `source`.
fn failed(path: &Path, source: PortError) -> EngineError {
    EngineError::Boundary {
        path: path.display().to_string(),
        source,
    }
}
