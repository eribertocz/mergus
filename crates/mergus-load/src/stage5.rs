//! What this crate gives stage 5 of a run (MG-REQ-0704): the extractions, the snapshot of raw
//! and the measure of the bytes scanned, each run once by the run cycle.

use mergus_plan::StepFailure;
use mergus_ports::CancelToken;

/// Loads one table, or says why it did not; it can run again after it failed.
type Load<'a> = Box<dyn FnMut(&CancelToken) -> Result<(), StepFailure> + 'a>;

/// One extraction, run before any segment (MG-REQ-0704): typically the chunk load of one
/// table by [`crate::load_table`].
pub struct Extraction<'a> {
    /// The connection of the table.
    pub connection: String,
    /// The lowercase name the models read the table by, `raw.<table>`.
    pub table: String,
    load: Load<'a>,
}

impl<'a> Extraction<'a> {
    /// The extraction of `table` of `connection` by `load`, which can run again after it failed.
    #[must_use]
    pub fn new(
        connection: impl Into<String>,
        table: impl Into<String>,
        load: impl FnMut(&CancelToken) -> Result<(), StepFailure> + 'a,
    ) -> Self {
        Self {
            connection: connection.into(),
            table: table.into(),
            load: Box::new(load),
        }
    }

    /// Loads the table; one that failed goes on from the last part it had (MG-REQ-0753.2).
    ///
    /// # Errors
    ///
    /// Fails with why the table was not loaded.
    pub fn run(&mut self, cancel: &CancelToken) -> Result<(), StepFailure> {
        (self.load)(cancel)
    }
}

/// Takes the snapshot of raw that the segments read, once, after every extraction ran:
/// typically [`crate::take_raw_snapshot`] of the store, which is closed then, so that the
/// segments attach raw read-only without it.
pub type RawSnapshot<'a> = Box<dyn FnOnce() -> Result<Option<i64>, StepFailure> + 'a>;

/// Measures the bytes the plan scans at the snapshot of raw the segments read, once the
/// extractions ran: typically [`crate::measure_raw`] of the raw tables the computed steps
/// read (MG-REQ-0718.2).
pub type BytesScanned<'a> = Box<dyn FnOnce(Option<i64>) -> Result<u64, StepFailure> + 'a>;
