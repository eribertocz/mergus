//! The rows of a segment given to its caller one batch at a time, in no file: how a Polars
//! step reads raw (MG-REQ-0679.3).

use std::sync::mpsc::{Receiver, sync_channel};
use std::thread::{Builder, JoinHandle};

use arrow::record_batch::RecordBatch;
use mergus_ports::{CancelToken, Database, FileSystem, PortError};

use crate::checks::declared;
use crate::error::refused;
use crate::output::stream;
use crate::segment::{locked_session, prepare, unless_cancelled};
use crate::{EngineError, Segment};

/// The rows of a segment, whose query runs in a thread of its own: DuckDB computes a batch
/// only once the one before it was taken, so at most two are held. Dropping them stops the
/// query, and waits for the thread, which closes the session.
#[derive(Debug)]
pub struct SegmentRows {
    /// The batches; `None` once the query ended.
    batches: Option<Receiver<Result<RecordBatch, EngineError>>>,
    query: Option<JoinHandle<()>>,
}

/// Opens the session of `segment` as [`run_segment`](crate::run_segment) does, attached
/// read-only at its snapshot and locked, checks the result its SQL describes, then gives its
/// rows in the types its output declares instead of writing them: the boundary of the output
/// is not used and no file is created.
///
/// # Errors
///
/// As [`run_segment`](crate::run_segment); a failure while the rows are computed comes as the
/// last item, [`EngineError::Cancelled`] once `cancel` is set.
pub fn read_segment(
    database: &dyn Database,
    files: &dyn FileSystem,
    segment: Segment,
    cancel: &CancelToken,
) -> Result<SegmentRows, EngineError> {
    for table in segment.inputs.iter().chain([&segment.output]) {
        declared(table)?;
    }
    unless_cancelled(cancel)?;
    let mut session = locked_session(database, &segment, cancel)?;
    prepare(session.as_mut(), files, &segment, cancel)
        .map_err(|error| refused(&segment.output.name, error))?;
    // Of no capacity: a batch is handed over only when it is asked for.
    let (sender, batches) = sync_channel(0);
    let cancel = cancel.clone();
    let query = Builder::new()
        .name("mergus-segment-rows".to_owned())
        .spawn(move || {
            let read = stream(session.as_mut(), &segment, &cancel, &mut |batch| {
                let given = sender.send(Ok(batch.clone()));
                given.map_err(|_| PortError::Failed("the reader stopped".to_owned()).into())
            });
            if let Err(error) = read {
                // Nobody receives it when the rows were dropped, which stopped the query.
                let _ = sender.send(Err(refused(&segment.output.name, error)));
            }
        })
        .map_err(|error| PortError::Failed(format!("no thread to read with: {error}")))?;
    Ok(SegmentRows {
        batches: Some(batches),
        query: Some(query),
    })
}

impl SegmentRows {
    /// Stops the query and waits for its thread; returns whether it ended without a panic.
    fn close(&mut self) -> bool {
        self.batches = None;
        self.query.take().is_none_or(|query| query.join().is_ok())
    }
}

impl Iterator for SegmentRows {
    type Item = Result<RecordBatch, EngineError>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.batches.as_ref()?.recv() {
            Ok(Ok(batch)) => Some(Ok(batch)),
            Ok(Err(error)) => {
                self.close();
                Some(Err(error))
            }
            // The thread ended. One that panicked did not give every row.
            Err(_) => {
                let ended = self.close();
                let lost = || PortError::Failed("the query of a segment stopped".to_owned());
                (!ended).then(|| Err(lost().into()))
            }
        }
    }
}

impl Drop for SegmentRows {
    fn drop(&mut self) {
        self.close();
    }
}
