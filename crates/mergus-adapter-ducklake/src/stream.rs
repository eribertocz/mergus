//! The stream of `read_at` (MG-REQ-0279): the rows of one query, given batch by batch as
//! DuckDB produces them.

use std::sync::mpsc::{Receiver, sync_channel};
use std::thread::{Builder, JoinHandle};

use arrow::array::{RecordBatch, RecordBatchReader};
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use mergus_ports::{DatabaseConnection, PortError, SqlText, SqlValue, message};

use crate::DuckLakeError;
use crate::held::with_types;

/// The rows of a query that runs on a connection of its own, in a thread of its own. The
/// thread hands over each batch before the database produces the next one, so the stream
/// never holds more than the batch it gives and the one the thread waits with. The adapter's
/// connection stays free: a table can be read and written back at the same time.
///
/// Dropping the stream stops the query.
pub(crate) struct Rows {
    /// The first batch, read when the stream was opened.
    first: Option<RecordBatch>,
    /// The batches after it; `None` once the query ended.
    rest: Option<Receiver<Result<RecordBatch, PortError>>>,
    reader: Option<JoinHandle<()>>,
}

impl Rows {
    /// Runs `sql` with `params` on `connection` and waits for its first batch. The statement
    /// `last` runs once the query ended or was stopped, such as the drop of a table it read.
    ///
    /// # Errors
    ///
    /// Fails with the port's error when the query fails before its first batch.
    pub(crate) fn open(
        mut connection: Box<dyn DatabaseConnection>,
        sql: SqlText,
        params: Vec<SqlValue>,
        last: Option<SqlText>,
    ) -> Result<Self, PortError> {
        // Of no capacity: a batch is handed over only when the consumer asks for it.
        let (sender, receiver) = sync_channel(0);
        let reader = Builder::new()
            .name("mergus-read-at".to_owned())
            .spawn(move || {
                let mut give = |batch| {
                    sender
                        .send(Ok(batch))
                        .map_err(|_| PortError::Failed(message!("adapter-ducklake-reader-stopped")))
                };
                let read = connection.query_arrow_each(&sql, &params, &mut give);
                // Best effort: what it drops lives in the memory of the session.
                let _ = last.map(|last| connection.execute(&last, &[]));
                if let Err(error) = read {
                    // Nobody receives it when the stream was dropped, which stopped the query.
                    let _ = sender.send(Err(error));
                }
            })
            .map_err(|error| PortError::Failed(message!("adapter-ducklake-no-thread", error)))?;
        let mut rows = Self {
            first: None,
            rest: Some(receiver),
            reader: Some(reader),
        };
        rows.first = rows.receive().transpose()?;
        Ok(rows)
    }

    /// The schema of the first batch, `None` when the query gives no batch.
    pub(crate) fn schema(&self) -> Option<SchemaRef> {
        self.first.as_ref().map(RecordBatch::schema)
    }

    /// These rows as the stream of a table of `schema`.
    pub(crate) fn with_schema(self, schema: SchemaRef) -> Stream {
        Stream { rows: self, schema }
    }

    /// The next batch of the query, `None` once it ended. After its end or its first error
    /// nothing is received.
    fn receive(&mut self) -> Option<Result<RecordBatch, PortError>> {
        let rest = self.rest.take()?;
        match rest.recv() {
            Ok(Ok(batch)) => {
                self.rest = Some(rest);
                Some(Ok(batch))
            }
            Ok(Err(error)) => {
                self.close();
                Some(Err(error))
            }
            // The thread ended. One that panicked did not give every row.
            Err(_) => {
                let ended = self.close();
                (!ended).then(|| Err(PortError::Failed(message!("adapter-ducklake-read-stopped"))))
            }
        }
    }

    /// Stops the query and waits for its thread, which closes its connection; returns
    /// whether the thread ended without a panic.
    fn close(&mut self) -> bool {
        self.rest = None;
        self.reader
            .take()
            .is_none_or(|reader| reader.join().is_ok())
    }
}

impl Drop for Rows {
    fn drop(&mut self) {
        self.close();
    }
}

/// [`Rows`] with the schema of their table.
pub(crate) struct Stream {
    rows: Rows,
    schema: SchemaRef,
}

impl Iterator for Stream {
    type Item = Result<RecordBatch, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(first) = self.rows.first.take() {
            return Some(with_types(first, &self.schema));
        }
        let batch = self.rows.receive()?;
        let failed = |error| ArrowError::ExternalError(Box::new(DuckLakeError::Port(error)));
        Some(
            batch
                .map_err(failed)
                .and_then(|batch| with_types(batch, &self.schema)),
        )
    }
}

impl RecordBatchReader for Stream {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }
}
