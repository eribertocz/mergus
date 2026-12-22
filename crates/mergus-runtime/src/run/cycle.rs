//! One run cycle: its scratch directory and candidates from start to end (MG-REQ-0503,
//! MG-REQ-0705, MG-REQ-0707, MG-REQ-0708), its limits (MG-REQ-0718) and its finalizer
//! (MG-REQ-0709).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_plan::{Cleared, Plan};
use mergus_ports::{Clock, FileLock, FileSystem};

use super::candidate::Candidates;
use super::deadline::watched;
use super::events::{NoEvents, StepEvents};
use super::execute::{Stage, extract};
use super::limits::Meter;
use super::work_zone::{open_scratch, other_run_alive, release, remove_scratch};
use super::{CancelToken, Executed, Extraction, Limits, RunError, RunReport, Work, WorkZone};

/// A plan whose unnamed candidates [`Run::adopt`] deleted: the only way to stage 5.
#[derive(Debug)]
pub struct Adopted<'p> {
    plan: &'p Plan,
    pinned: BTreeMap<String, PathBuf>,
}

impl Adopted<'_> {
    /// The plan.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        self.plan
    }

    /// The plan with `pinned`, the result file of each skipped model read pinned from
    /// another environment's manifest, by model: a skipped step without a complete candidate
    /// gives its readers that file (MG-REQ-1203.2).
    #[must_use]
    pub fn with_pinned(self, pinned: BTreeMap<String, PathBuf>) -> Self {
        Self { pinned, ..self }
    }
}

/// A run in progress: it owns its scratch directory, `.mergus/work/runs/<run_id>/`, and is
/// alive while it holds the lock `.mergus/work/runs/<run_id>.lock` (MG-REQ-0503.3).
///
/// The finalizer cannot be skipped: [`Run::finish`] runs it and returns the report, and a
/// run dropped without it is finalized on drop, its own failures then unreported.
pub struct Run<'a> {
    files: &'a dyn FileSystem,
    root: &'a Path,
    run_id: String,
    cancel: CancelToken,
    meter: Meter<'a>,
    scratch: PathBuf,
    lock: Option<FileLock>,
    available: BTreeSet<String>,
    model_wall_times: BTreeMap<String, Duration>,
}

impl<'a> Run<'a> {
    /// Starts the run `run_id` of the project at `root`: takes its lock, deletes the scratch
    /// directories of the runs that are not alive (MG-REQ-0503.1, MG-REQ-0503.3) and the
    /// incomplete candidates (MG-REQ-0707.1), and creates its own scratch directory.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when the work zone cannot be read or written.
    pub fn begin(
        files: &'a dyn FileSystem,
        root: &'a Path,
        run_id: &str,
        cancel: CancelToken,
    ) -> Result<Self, RunError> {
        Self::start(
            files,
            root,
            run_id,
            cancel,
            Meter::new(Limits::default(), None),
        )
    }

    /// [`Run::begin`] with `limits`, its wall time measured on `clock` from now
    /// (MG-REQ-0718.2).
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when the work zone cannot be read or written.
    pub fn begin_with_limits(
        files: &'a dyn FileSystem,
        root: &'a Path,
        run_id: &str,
        cancel: CancelToken,
        limits: Limits,
        clock: &'a dyn Clock,
    ) -> Result<Self, RunError> {
        Self::start(files, root, run_id, cancel, Meter::new(limits, Some(clock)))
    }

    fn start(
        files: &'a dyn FileSystem,
        root: &'a Path,
        run_id: &str,
        cancel: CancelToken,
        meter: Meter<'a>,
    ) -> Result<Self, RunError> {
        let (scratch, lock) = open_scratch(files, root, run_id)?;
        let available = match Candidates::new(files, root, &scratch).prune_unverified() {
            Ok(available) => available,
            Err(error) => {
                // No run exists to finalize: remove the scratch directory and release the
                // lock here. The start's own error is the one reported.
                drop(remove_scratch(files, root, &scratch));
                drop(release(files, root, run_id, lock));
                return Err(error);
            }
        };
        Ok(Self {
            files,
            root,
            run_id: run_id.to_owned(),
            cancel,
            meter,
            scratch,
            lock: Some(lock),
            available,
            model_wall_times: BTreeMap::new(),
        })
    }

    /// The run with `limits`, the `wall_time` of each model that declares one, by model,
    /// measured on the run's clock from the start of the model's step and checked between
    /// its batches (MG-REQ-0739.2); a run begun without a clock measures none.
    #[must_use]
    pub fn with_model_wall_times(mut self, limits: BTreeMap<String, Duration>) -> Self {
        self.model_wall_times = limits;
        self
    }

    /// The fingerprints of the complete candidates, for the plan's available results
    /// (MG-REQ-0707.1).
    #[must_use]
    pub fn available(&self) -> &BTreeSet<String> {
        &self.available
    }

    /// The run's scratch directory.
    #[must_use]
    pub fn scratch(&self) -> &Path {
        &self.scratch
    }

    /// The run's cancel token.
    #[must_use]
    pub fn cancel(&self) -> &CancelToken {
        &self.cancel
    }

    /// Takes `plan` as the run's plan: deletes every complete candidate no step of it names
    /// when no other run of the project is alive, and keeps them otherwise (MG-REQ-0707.2),
    /// and returns the plan adopted, which stage 5 needs.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when a candidate cannot be deleted, and with
    /// [`RunError::Scratch`] when the locks of the other runs cannot be read.
    pub fn adopt<'p>(&self, plan: &'p Plan) -> Result<Adopted<'p>, RunError> {
        if !other_run_alive(self.files, self.root, &self.run_id)? {
            Candidates::new(self.files, self.root, &self.scratch).prune_unnamed(plan)?;
        }
        Ok(Adopted {
            plan,
            pinned: BTreeMap::new(),
        })
    }

    /// The first part of stage 5: runs `extractions` in order, once stage 4 cleared the plan,
    /// within the run's limits. The plan is then made once more with the raw tokens they
    /// leave, before [`Run::execute`] runs its steps (MG-REQ-0704.3). Returns
    /// [`Executed::Cancelled`] when the run was cancelled, `None` when every one ran.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Extraction`] for the first extraction that failed, or with
    /// [`RunError::Limit`] when a limit stopped the run.
    pub fn extract(
        &self,
        _cleared: &Cleared,
        mut extractions: Vec<Extraction<'_>>,
    ) -> Result<Option<Executed>, RunError> {
        watched(&self.cancel, &self.meter, |engines| {
            extract(&mut extractions, (&self.cancel, engines), &self.meter)
        })
    }

    /// Stage 5: executes the adopted plan, which stage 4 cleared, with `work`
    /// (MG-REQ-0704), any extraction of `work` first, within the run's limits
    /// (MG-REQ-0718.2): the engines see a token that is set at the wall-time deadline, so the
    /// work in flight stops there.
    ///
    /// # Errors
    ///
    /// Fails with the [`RunError`] of the first failed step in plan order, or of an
    /// extraction, or with [`RunError::Limit`] when a limit stopped the run.
    pub fn execute(
        &self,
        adopted: &Adopted<'_>,
        cleared: &Cleared,
        work: &mut Work<'_>,
    ) -> Result<Executed, RunError> {
        self.execute_with_events(adopted, cleared, work, &mut NoEvents)
    }

    /// [`Run::execute`], reporting the start and the end of each computed step to `events`
    /// (MG-REQ-0710.2).
    ///
    /// # Errors
    ///
    /// As [`Run::execute`].
    pub fn execute_with_events(
        &self,
        adopted: &Adopted<'_>,
        _cleared: &Cleared,
        work: &mut Work<'_>,
        events: &mut dyn StepEvents,
    ) -> Result<Executed, RunError> {
        let plan = adopted.plan;
        let candidates = Candidates::new(self.files, self.root, &self.scratch);
        watched(&self.cancel, &self.meter, |engines| {
            let stage = Stage {
                candidates: &candidates,
                files: self.files,
                root: self.root,
                scratch: &self.scratch,
                run_id: &self.run_id,
                cancel: &self.cancel,
                engines,
                meter: &self.meter,
                model_wall_times: &self.model_wall_times,
                pinned: &adopted.pinned,
            };
            stage.execute(plan, work, events)
        })
    }

    /// The finalizer: ends the run, whether it succeeded, failed, was cancelled or stopped
    /// by a limit. Deletes the scratch directory, with the run's own incomplete candidates,
    /// then releases the run's lock; keeps the complete candidates and touches nothing of
    /// another run (MG-REQ-0503.1, MG-REQ-0708.2, MG-REQ-0709.1). Returns the
    /// report of `outcome`, with the finalizer's own failures as warnings after it
    /// (MG-REQ-0709.2). Notifications are a no-op (MG-REQ-0709.3).
    #[must_use]
    pub fn finish(mut self, outcome: Result<Executed, RunError>) -> RunReport {
        let warnings = self.finalize();
        RunReport { outcome, warnings }
    }

    /// Hands the scratch directory and the lock to the finalizer, which removes them after
    /// the journal load and the lease (MG-REQ-1102.6): [`Run::finish`] and dropping the run
    /// then leave them.
    pub fn hand_over(&mut self) -> WorkZone {
        WorkZone {
            root: self.root.to_path_buf(),
            scratch: Some(self.scratch.clone()),
            run_id: self.run_id.clone(),
            lock: self.lock.take(),
        }
    }

    /// Cleans the run's work zone and releases its lock, once, and returns what failed.
    fn finalize(&mut self) -> Vec<RunError> {
        let Some(lock) = self.lock.take() else {
            return Vec::new();
        };
        let removed = remove_scratch(self.files, self.root, &self.scratch);
        let released = release(self.files, self.root, &self.run_id, lock);
        [removed.err(), released.err()]
            .into_iter()
            .flatten()
            .collect()
    }
}

impl Drop for Run<'_> {
    /// Finalizes a run its caller did not finish, so no path skips the finalizer.
    fn drop(&mut self) {
        // Nobody is left to report to: the caller dropped the run without its report.
        drop(self.finalize());
    }
}
