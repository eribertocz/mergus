//! What this crate gives stage 5 of a run (MG-REQ-0704): the extractions, the snapshot of raw
//! and the measure of the bytes scanned, each run once by the run cycle.

use mergus_plan::StepFailure;
use mergus_ports::CancelToken;

/// One extraction, run before any segment (MG-REQ-0704): typically the chunk load of one
/// table by [`crate::load_table`].
pub type Extraction<'a> = Box<dyn FnMut(&CancelToken) -> Result<(), StepFailure> + 'a>;

/// Takes the snapshot of raw that the segments read, once, after every extraction ran:
/// typically [`crate::raw_snapshot`] of the raw adapter, which is closed then, so that the
/// segments attach raw read-only without it.
pub type RawSnapshot<'a> = Box<dyn FnOnce() -> Result<Option<i64>, StepFailure> + 'a>;

/// Measures the bytes the plan scans at the snapshot of raw the segments read, once the
/// extractions ran: typically [`crate::measure_raw`] of the raw tables the computed steps
/// read (MG-REQ-0718.2).
pub type BytesScanned<'a> = Box<dyn FnOnce(Option<i64>) -> Result<u64, StepFailure> + 'a>;
