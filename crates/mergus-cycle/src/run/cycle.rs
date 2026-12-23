// size: one run cycle: each stage in the order it runs, on the same private state
//! One run cycle: its scratch directory and candidates from start to end (MG-REQ-0503,
//! MG-REQ-0705, MG-REQ-0707, MG-REQ-0708), its limits (MG-REQ-0718) and its finalizer
//! (MG-REQ-0709).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_plan::{Cleared, Plan};
use mergus_ports::{CancelToken, Clock, FileLock, FileSystem, Resources};
use mergus_publish::{CANDIDATES, work_path};

use super::adopted::Adopted;
use super::candidate::{Candidates, PREVIEWS};
use super::deadline::watched;
use super::events::{NoEvents, StepEvents};
use super::execute::Stage;
use super::limits::Meter;
use super::work_zone::{open_scratch, other_run_alive, release, remove_scratch};
use super::{Executed, Limits, RunError, RunReport, Work, WorkZone};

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
    /// Where the results are kept: the candidates, or those of the previews of one model.
    results: PathBuf,
    lock: Option<FileLock>,
    available: BTreeSet<String>,
    /// The models of the project, whose results it keeps; `None` keeps those of its plan.
    models: Option<BTreeSet<String>>,
    model_wall_times: BTreeMap<String, Duration>,
    /// What its models share, when the database has limits (MG-REQ-0716).
    pub(super) resources: Option<Resources>,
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
            (
                Meter::new(Limits::default(), None),
                work_path(root, CANDIDATES),
            ),
        )
    }

    /// Starts a preview of `model` (MG-REQ-0680): a run cycle whose results are kept apart, in
    /// the model's own folder of `.mergus/work/previews`, so that no run deletes them and none of
    /// them is ever published.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when the work zone cannot be read or written.
    pub fn begin_preview(
        files: &'a dyn FileSystem,
        root: &'a Path,
        run_id: &str,
        cancel: CancelToken,
        model: &str,
    ) -> Result<Self, RunError> {
        let meter = Meter::new(Limits::default(), None);
        let results = work_path(root, PREVIEWS).join(model);
        Self::start(files, root, run_id, cancel, (meter, results))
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
        let results = (Meter::new(limits, Some(clock)), work_path(root, CANDIDATES));
        Self::start(files, root, run_id, cancel, results)
    }

    fn start(
        files: &'a dyn FileSystem,
        root: &'a Path,
        run_id: &str,
        cancel: CancelToken,
        (meter, results): (Meter<'a>, PathBuf),
    ) -> Result<Self, RunError> {
        let (scratch, lock) = open_scratch(files, root, run_id)?;
        let kept = Candidates::at((files, root), &scratch, results.clone());
        let available = match kept.prune_incomplete() {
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
            results,
            lock: Some(lock),
            available,
            models: None,
            model_wall_times: BTreeMap::new(),
            resources: None,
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

    /// The fingerprints of the results a run of the project at `root` that starts now would find
    /// in work, deleting nothing and taking no lock: what makes a plan the one of that run
    /// (MG-REQ-0712). No row is read, so a result whose rows were damaged counts
    /// (MG-REQ-0707.1).
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when the work zone cannot be read.
    pub fn results(files: &dyn FileSystem, root: &Path) -> Result<BTreeSet<String>, RunError> {
        Candidates::new(files, root, root).opening()
    }

    /// The run of the project of `models`: [`Run::adopt`] keeps the last result of each of them
    /// its plan leaves out (MG-REQ-0707.2).
    #[must_use]
    pub fn with_models(mut self, models: BTreeSet<String>) -> Self {
        self.models = Some(models);
        self
    }

    /// The fingerprints of the complete candidates, for the plan's available results
    /// (MG-REQ-0707.1). Their rows are not checked: [`Run::verify`] checks those a plan reads.
    #[must_use]
    pub fn available(&self) -> &BTreeSet<String> {
        &self.available
    }

    /// Checks the rows of the results this run keeps for `fingerprints`, those that a computed
    /// step, a test or the publication reads, against their checksums, before any is read.
    /// Deletes each one that does not match and returns its fingerprint: the plan is then made
    /// again without it (MG-REQ-0707.1).
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when one cannot be read or deleted.
    pub fn verify(&self, fingerprints: &BTreeSet<String>) -> Result<BTreeSet<String>, RunError> {
        self.candidates().prune_damaged(fingerprints)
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

    /// Takes `plan` as the run's plan and returns it adopted, which stage 5 needs. Each result
    /// in work it names becomes the last one of its model. When no other run of the project is
    /// alive, deletes every complete candidate no step of it names that is the last one of no
    /// model of the project ([`Run::with_models`]) (MG-REQ-0707.2).
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when a candidate cannot be deleted, and with
    /// [`RunError::Scratch`] when the locks of the other runs cannot be read.
    pub fn adopt<'p>(&self, plan: &'p Plan) -> Result<Adopted<'p>, RunError> {
        self.candidates().claim(plan)?;
        if !other_run_alive(self.files, self.root, &self.run_id)? {
            let steps = plan.document().steps.iter();
            let planned = || steps.map(|step| step.model.clone()).collect();
            let models = self.models.clone().unwrap_or_else(planned);
            self.candidates().prune_obsolete(plan, &models)?;
        }
        Ok(Adopted::new(plan))
    }

    /// Takes `plan` as the plan of a preview, deleting nothing: it names a part of the steps of
    /// the model only.
    #[must_use]
    pub fn keeping(plan: &Plan) -> Adopted<'_> {
        Adopted::new(plan)
    }

    /// The results this run keeps.
    fn candidates(&self) -> Candidates<'_> {
        Candidates::at((self.files, self.root), &self.scratch, self.results.clone())
    }

    /// The file of the result this run keeps for `fingerprint`, whether it exists or not.
    #[must_use]
    pub fn result(&self, fingerprint: &str) -> PathBuf {
        self.candidates().result(fingerprint)
    }

    /// The file of the complete candidate a run left for `fingerprint`, when it has one that
    /// opens: a preview reads it, once [`Run::candidate_is_whole`], and never deletes it.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when it cannot be read.
    pub fn candidate(&self, fingerprint: &str) -> Result<Option<PathBuf>, RunError> {
        let runs = Candidates::new(self.files, self.root, &self.scratch);
        let opens = runs.opens(fingerprint)?;
        Ok(opens.then(|| runs.result(fingerprint)))
    }

    /// Whether the rows of the candidate a run left for `fingerprint` match its checksum
    /// (MG-REQ-0707.1): reads them all.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when they cannot be read.
    pub fn candidate_is_whole(&self, fingerprint: &str) -> Result<bool, RunError> {
        Candidates::new(self.files, self.root, &self.scratch).is_verified(fingerprint)
    }

    /// Records `results`, the fingerprint of each step this preview kept, by name, and deletes
    /// the results it made obsolete when no other run of the project is alive: those of an
    /// earlier text of a step, and those of the names `current` refuses, which the model no
    /// longer has. The results of its other steps stay (MG-REQ-0680.3).
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when the work zone cannot be read or written, and with
    /// [`RunError::Scratch`] when the locks of the other runs cannot be read.
    pub fn keep_previews(
        &self,
        results: &BTreeMap<String, String>,
        current: &dyn Fn(&str) -> bool,
    ) -> Result<(), RunError> {
        let alone = !other_run_alive(self.files, self.root, &self.run_id)?;
        self.candidates().keep_named(results, current, alone)
    }

    /// Deletes the result this run keeps for `fingerprint`, which no later one may reuse.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when it cannot be deleted.
    pub fn forget(&self, fingerprint: &str) -> Result<(), RunError> {
        self.candidates().remove(fingerprint)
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
        mut extractions: Vec<mergus_load::Extraction<'_>>,
    ) -> Result<Option<Executed>, RunError> {
        watched(&self.cancel, &self.meter, |engines| {
            super::extract::extract(&mut extractions, (&self.cancel, engines), &self.meter)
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
        self.steps(adopted, work, events)
    }

    /// Computes the steps of `adopted`, the plan of a preview (MG-REQ-0680). No gate cleared
    /// it: a preview publishes nothing.
    ///
    /// # Errors
    ///
    /// As [`Run::execute`].
    pub fn preview(
        &self,
        adopted: &Adopted<'_>,
        work: &mut Work<'_>,
    ) -> Result<Executed, RunError> {
        self.steps(adopted, work, &mut NoEvents)
    }

    /// Runs the steps of `adopted` with `work`, reporting to `events`.
    fn steps(
        &self,
        adopted: &Adopted<'_>,
        work: &mut Work<'_>,
        events: &mut dyn StepEvents,
    ) -> Result<Executed, RunError> {
        let plan = adopted.plan();
        let candidates = self.candidates();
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
                resources: self.resources,
                pinned: adopted.pinned(),
                tests: adopted.tests(),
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
