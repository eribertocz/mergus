//! What stage 5 runs: the work of each computed model and the extractions, given by the
//! caller, which maps the read project onto the engines.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::{Database, FileSystem, SessionLimit};

use super::{CancelToken, RunError, StepFailure};

/// What one model's work sees when it runs.
#[derive(Debug)]
pub struct StepContext<'a> {
    /// The model.
    pub model: &'a str,
    /// The result file, Arrow IPC, of each input that is a step of the plan with a result:
    /// a model computed earlier in the run, or the candidate a `skip` step names. Other
    /// inputs, such as raw tables, are the work's own.
    pub inputs: &'a BTreeMap<String, PathBuf>,
    /// Where the work leaves its rows, as an Arrow IPC file.
    pub output: &'a Path,
    /// The model's own fresh directory in the run's scratch directory.
    pub scratch: &'a Path,
    /// The run's cancel token.
    pub cancel: &'a CancelToken,
    /// The snapshot of raw that every segment of the run reads, taken once after the
    /// extractions (MG-REQ-0704); `None` when the run reads no raw or raw has no commit yet.
    pub raw_snapshot: Option<i64>,
    /// The limit of each DuckDB session the work opens: the share of one model
    /// (MG-REQ-0716); `None` leaves its database as it is.
    pub session: Option<SessionLimit>,
}

impl StepContext<'_> {
    /// What `work` gives on `database` with each session limited to [`StepContext::session`].
    pub(crate) fn on<T>(
        &self,
        database: &dyn Database,
        work: impl FnOnce(&dyn Database) -> T,
    ) -> T {
        let limited = self.session.and_then(|limit| database.limited_to(limit));
        work(limited.as_deref().unwrap_or(database))
    }
}

/// The work of one model: runs its segments and leaves its rows at
/// [`StepContext::output`].
pub trait ModelWork: Send + Sync {
    /// Runs the model.
    ///
    /// # Errors
    ///
    /// Fails with the [`StepFailure`] of the engine.
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure>;

    /// Stores the rows [`ModelWork::run`] left at [`StepContext::output`] where the model keeps
    /// them besides its candidate, once they passed its tests (MG-REQ-0803.3). The default
    /// stores nothing.
    ///
    /// # Errors
    ///
    /// Fails with the [`StepFailure`] of the store.
    fn keep(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let _ = context;
        Ok(())
    }
}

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

/// What stage 5 runs, beyond the plan.
pub struct Work<'a> {
    /// The extractions, run in order before any segment.
    pub extractions: Vec<Extraction<'a>>,
    /// Takes the snapshot of raw the segments read, after the extractions; `None` when no
    /// segment reads raw.
    pub raw_snapshot: Option<RawSnapshot<'a>>,
    /// The work of each model, by name. Every model the plan computes needs one.
    pub models: BTreeMap<String, Box<dyn ModelWork + 'a>>,
    /// Measures the bytes the plan reads, the sum of the sizes of the DuckLake files it
    /// reads at the snapshot of raw, checked against `bytes_scanned` once, after the
    /// extractions and before the first segment (MG-REQ-0718.2); `None` reads no file.
    pub bytes_scanned: Option<BytesScanned<'a>>,
}

/// The scratch directory of the step of `model` under the run's scratch directory `scratch`
/// of the project at `root`, created.
pub(super) fn step_scratch(
    files: &dyn FileSystem,
    (root, scratch): (&Path, &Path),
    model: &str,
) -> Result<PathBuf, RunError> {
    let step = scratch.join("steps").join(model);
    files
        .create_dir_all(&step)
        .map_err(|error| RunError::scratch(root, &step, &error))?;
    Ok(step)
}
