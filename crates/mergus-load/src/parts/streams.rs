//! The rows of the parts of a load, read one Arrow stream after another (MG-REQ-0469.2).

use std::io::{Read, Take};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arrow::array::{RecordBatch, RecordBatchReader};
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::ipc::reader::StreamReader;
use mergus_ports::SeekRead;

use crate::raw_rows::conform_added;

/// The bytes of several Arrow streams, which one reader after another reads.
#[derive(Clone)]
pub(super) struct Shared(Arc<Mutex<Take<Box<dyn SeekRead>>>>);

impl Shared {
    pub(super) fn new(bytes: Take<Box<dyn SeekRead>>) -> Self {
        Self(Arc::new(Mutex::new(bytes)))
    }

    /// What is left to read; a reader that panicked leaves it where it was.
    fn left(&self) -> MutexGuard<'_, Take<Box<dyn SeekRead>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Read for Shared {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.left().read(buffer)
    }
}

/// The rows of several Arrow streams, one after another in one file.
pub(super) struct Rows {
    pub(super) schema: SchemaRef,
    /// The streams; `None` once nothing is left to read.
    pub(super) source: Option<Shared>,
    /// The one being read.
    pub(super) reader: Option<StreamReader<Shared>>,
}

impl Rows {
    /// The next batch; the reader of a stream is made when the one before it ends.
    fn read(&mut self) -> Result<Option<RecordBatch>, ArrowError> {
        loop {
            if let Some(reader) = &mut self.reader
                && let Some(batch) = reader.next()
            {
                return conform_added(&batch?, &self.schema).map(Some);
            }
            self.reader = None;
            match &self.source {
                Some(source) if source.left().limit() > 0 => {
                    self.reader = Some(StreamReader::try_new(source.clone(), None)?);
                }
                _ => return Ok(None),
            }
        }
    }
}

impl Iterator for Rows {
    type Item = Result<RecordBatch, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        let read = self.read();
        if read.is_err() {
            // Nothing follows a stream that cannot be read.
            (self.source, self.reader) = (None, None);
        }
        read.transpose()
    }
}

impl RecordBatchReader for Rows {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }
}
