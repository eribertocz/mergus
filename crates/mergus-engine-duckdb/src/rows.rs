//! The rows of a segment given to its caller one batch at a time, in no file: how a Polars
//! step reads raw (MG-REQ-0679.3).

use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use arrow::record_batch::RecordBatch;
use mergus_ports::{CancelToken, Database, FileSystem, PortError, message};

use crate::checks::declared;
use crate::error::refused;
use crate::input::Held;
use crate::output::{StepResult, stream};
use crate::segment::{locked_session, prepare, unless_cancelled};
use crate::{EngineError, Segment};

/// The rows of a segment, whose query runs in a thread of its own: DuckDB computes a batch
/// only once the one before it was taken, so at most two are held. Dropping them interrupts
/// the query, whatever it computes, and waits for the thread, which closes the session.
#[derive(Debug)]
pub struct SegmentRows {
    /// The batches; `None` once the query ended.
    batches: Option<Receiver<Result<RecordBatch, EngineError>>>,
    query: Option<JoinHandle<()>>,
    /// The token of the caller, and the one the query watches, which a drop sets too.
    cancel: CancelToken,
    stop: CancelToken,
}

/// How often a reader that waits for a batch looks at the token of its caller.
const POLL: Duration = Duration::from_millis(50);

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
    // It writes no file: what it reads is attached, in place.
    let held = Held::default();
    let mut session = locked_session(database, &segment, &held, cancel)?;
    let types = prepare(session.as_mut(), files, (&segment, &held), cancel)
        .map_err(|error| refused(&segment.output.name, error))?;
    let stop = CancelToken::new();
    session.interrupt_on(&stop);
    let watched = stop.clone();
    // Of no capacity: a batch is handed over only when it is asked for.
    let (sender, batches) = sync_channel(0);
    let query = Builder::new()
        .name("mergus-segment-rows".to_owned())
        .spawn(move || {
            let result = StepResult {
                segment: &segment,
                types,
                cancel: &watched,
            };
            let read = stream(session.as_mut(), &result, &mut |batch| {
                let given = sender.send(Ok(batch.clone()));
                given
                    .map_err(|_| PortError::Failed(message!("engine-duckdb-reader-stopped")).into())
            });
            if let Err(error) = read {
                // Nobody receives it when the rows were dropped, which stopped the query.
                let _ = sender.send(Err(refused(&segment.output.name, error)));
            }
        })
        .map_err(|error| PortError::Failed(message!("engine-duckdb-no-thread", error)))?;
    Ok(SegmentRows {
        batches: Some(batches),
        query: Some(query),
        cancel: cancel.clone(),
        stop,
    })
}

impl SegmentRows {
    /// Stops the query and waits for its thread; returns whether it ended without a panic.
    fn close(&mut self) -> bool {
        self.stop.cancel();
        self.batches = None;
        self.query.take().is_none_or(|query| query.join().is_ok())
    }
}

impl Iterator for SegmentRows {
    type Item = Result<RecordBatch, EngineError>;

    fn next(&mut self) -> Option<Self::Item> {
        let batches = self.batches.as_ref()?;
        let received = loop {
            if self.cancel.is_cancelled() {
                self.stop.cancel();
            }
            match batches.recv_timeout(POLL) {
                Err(RecvTimeoutError::Timeout) => {}
                received => break received,
            }
        };
        match received {
            Ok(Ok(batch)) => Some(Ok(batch)),
            Ok(Err(error)) => {
                self.close();
                Some(Err(error))
            }
            // The thread ended. One that panicked did not give every row.
            Err(_) => {
                let ended = self.close();
                let lost = || PortError::Failed(message!("engine-duckdb-query-stopped"));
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
