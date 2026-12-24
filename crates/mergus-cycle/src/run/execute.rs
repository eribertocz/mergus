// size: the scheduling of the steps and what each one ends with, on the same private state
//! Stage 5: executes the approved plan exactly (MG-REQ-0704). Extractions run first, in
//! order, then the snapshot of raw every segment reads is taken once; then each computed
//! step starts once every step it reads has finished, with at most the plan's
//! `max_parallel` running at once. A `skip` step runs nothing. The bytes the plan reads are
//! measured at that snapshot and checked once, before the first segment, and wall time
//! before each segment (MG-REQ-0718.2); the deadline also stops the work in flight.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_plan::Plan;
use mergus_ports::{Resources, SessionLimit};

use super::candidate::Candidates;
use super::events::{StepEnd, StepEvents};
use super::job::{Done, JobInputs};
use super::limits::Meter;
use super::owners::discard;
use super::progress::{Job, Progress, Ran};
use super::result_tests::{ResultTests, TestOrder};
use super::share::share_of;
use super::{CancelToken, Extraction, ModelWork, RunError, Work};

/// How stage 5 ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Executed {
    /// Every step of the plan has its result.
    Finished {
        /// The rows of each computed model.
        rows: BTreeMap<String, u64>,
    },
    /// The cancel token was set: no segment started after it (MG-REQ-0708).
    Cancelled,
}

impl Executed {
    /// The exit code of the run: 0, or 7 when cancelled (MG-REQ-0708.2).
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Finished { .. } => 0,
            Self::Cancelled => super::CANCELLED_EXIT_CODE,
        }
    }
}

/// Everything a step needs, shared by the threads of stage 5.
pub(crate) struct Stage<'a> {
    pub(crate) candidates: &'a Candidates<'a>,
    pub(crate) files: &'a dyn mergus_ports::FileSystem,
    pub(crate) root: &'a Path,
    pub(crate) scratch: &'a Path,
    pub(crate) run_id: &'a str,
    pub(crate) cancel: &'a CancelToken,
    /// The token the engines watch: the run's, or one also set at the wall-time deadline.
    pub(crate) engines: &'a CancelToken,
    pub(crate) meter: &'a Meter<'a>,
    /// The `wall_time` of each model that declares one (MG-REQ-0739.2).
    pub(crate) model_wall_times: &'a BTreeMap<String, std::time::Duration>,
    /// What the models share, when the database has limits (MG-REQ-0716).
    pub(crate) resources: Option<Resources>,
    /// The result file of each skipped model read pinned, used when it has no complete
    /// candidate (MG-REQ-1203.2), and of each model read that the plan leaves out.
    pub(crate) pinned: &'a BTreeMap<String, PathBuf>,
    /// The tests of the results stage 6 does not test (MG-REQ-0803.3).
    pub(crate) tests: Option<&'a dyn ResultTests>,
}

/// The codes of an extraction failure that stops its table only: a decided column the source
/// lacks (`MG-1005`, MG-REQ-1031.1) and a breaking change (`MG-0405`, MG-REQ-0407).
const TABLE_ONLY: [&str; 2] = ["MG-1005", "MG-0405"];

impl Stage<'_> {
    /// Runs the extractions of `work`, then the steps of `plan`, reporting each computed step
    /// to `events`.
    pub(crate) fn execute(
        &self,
        plan: &Plan,
        work: &mut Work<'_>,
        events: &mut dyn StepEvents,
    ) -> Result<Executed, RunError> {
        let tokens = (self.cancel, self.engines);
        if let Some(cancelled) = extract(&mut work.extractions, tokens, self.meter)? {
            return Ok(cancelled);
        }
        // One snapshot of raw for the whole run, taken once every extraction is done.
        let snapshot = match work.raw_snapshot.take() {
            Some(take) => take().map_err(RunError::RawSnapshot)?,
            None => None,
        };
        let scanned = match work.bytes_scanned.take() {
            Some(measure) => measure(snapshot).map_err(RunError::RawSnapshot)?,
            None => 0,
        };
        self.meter.check_bytes(scanned).map_err(RunError::Limit)?;
        let steps = &plan.document().steps;
        for step in steps
            .iter()
            .filter(|step| step.action == StepAction::Compute)
        {
            if !work.models.contains_key(&step.model) {
                return Err(RunError::NoWork(step.model.clone()));
            }
        }
        let share = share_of(steps, plan.document().max_parallel, self.resources);
        self.schedule(steps, &work.models, share, snapshot, events)
    }

    /// Runs the computed steps in dependency order, at most `limit` at once, each with its
    /// sessions limited to `session` and reading raw at `snapshot`.
    fn schedule(
        &self,
        steps: &[Step],
        models: &BTreeMap<String, Box<dyn ModelWork + '_>>,
        (limit, session): (usize, Option<SessionLimit>),
        snapshot: Option<i64>,
        events: &mut dyn StepEvents,
    ) -> Result<Executed, RunError> {
        let mut progress = self.progress(steps)?;
        let planned: BTreeSet<&str> = steps.iter().map(|step| step.model.as_str()).collect();
        thread::scope(|scope| {
            let (sender, receiver) = mpsc::channel::<Done<'_>>();
            loop {
                while progress.running < limit && progress.failures.is_empty() {
                    if self.cancel.is_cancelled() {
                        progress.cancelled = true;
                        break;
                    }
                    let Some(job) = progress.next_ready(&planned) else {
                        break;
                    };
                    let given = self.inputs_of(&progress, job.step(), models, (snapshot, session));
                    let sender = sender.clone();
                    progress.running += 1;
                    if let Job::Compute(step) = &job {
                        events.started(step);
                    }
                    scope.spawn(move || {
                        // The receiver lives until every thread is done.
                        let _ = sender.send(self.guarded(job, &given));
                    });
                }
                if progress.running == 0 {
                    break;
                }
                let Ok(done) = receiver.recv() else {
                    break;
                };
                // Counted here, beside the start, so that the loop never waits for a job that
                // has ended.
                progress.running = progress.running.saturating_sub(1);
                tell(&done, events);
                progress.record(steps, done.job.step(), done.ended);
            }
        });
        discard(self.candidates, self.run_id, progress.blocked(steps))?;
        progress.end()
    }

    /// What a job of `step` runs on, once every model it waits for has finished.
    fn inputs_of<'j>(
        &self,
        progress: &Progress<'_>,
        step: &Step,
        models: &'j BTreeMap<String, Box<dyn ModelWork + '_>>,
        (snapshot, session): (Option<i64>, Option<SessionLimit>),
    ) -> JobInputs<'j> {
        let named = self.tests.map(|tests| tests.named(&step.model));
        JobInputs {
            work: models.get(&step.model).map(AsRef::as_ref),
            inputs: progress.results_of(&step.inputs),
            named: progress.results_of(&named.unwrap_or_default()),
            later: progress
                .order
                .later
                .get(&step.model)
                .cloned()
                .unwrap_or_default(),
            snapshot,
            session,
        }
    }

    /// The progress before any computed step runs: `skip` steps are finished, with the
    /// candidate they name as their result when it is complete (MG-REQ-0704.1), else with
    /// their pinned result when they have one (MG-REQ-1203.2), as each model the plan leaves
    /// out (MG-REQ-0717.1).
    fn progress<'p>(&self, steps: &'p [Step]) -> Result<Progress<'p>, RunError> {
        let mut progress = Progress {
            pending: Vec::new(),
            finished: BTreeSet::new(),
            results: self.pinned.clone(),
            rows: BTreeMap::new(),
            running: 0,
            failures: BTreeMap::new(),
            cancelled: false,
            order: self
                .tests
                .map(|tests| TestOrder::of(steps, tests))
                .unwrap_or_default(),
            waiting: Vec::new(),
        };
        for step in steps {
            match step.action {
                StepAction::Compute => progress.pending.push(step),
                StepAction::Skip => {
                    // One marked as failed after the plan took it is still read, but never over
                    // a result pinned.
                    let read = self.candidates.is_available(&step.fingerprint)?
                        || !self.pinned.contains_key(&step.model)
                            && self.candidates.is_complete(&step.fingerprint)?;
                    if read {
                        let result = self.candidates.result(&step.fingerprint);
                        progress.results.insert(step.model.clone(), result);
                    }
                    progress.finished.insert(step.model.clone());
                }
            }
        }
        Ok(progress)
    }
}

/// Runs `extractions` in order; `Some` when the run's token cancelled them. `cancel` is that
/// token, and `engines` the one the extractions see. A failure that stops one table only lets
/// the other extractions run, then fails the run (MG-REQ-1031.1, MG-REQ-0407).
pub(crate) fn extract(
    extractions: &mut [Extraction<'_>],
    (cancel, engines): (&CancelToken, &CancelToken),
    meter: &Meter<'_>,
) -> Result<Option<Executed>, RunError> {
    let mut stopped = None;
    for extraction in extractions {
        if cancel.is_cancelled() {
            return Ok(Some(Executed::Cancelled));
        }
        if let Err(failure) = extraction(engines) {
            // An extraction stopped by the token ends the run cancelled (MG-REQ-0708),
            // or stopped at its wall time (MG-REQ-0718).
            if halted((cancel, engines), meter)? {
                return Ok(Some(Executed::Cancelled));
            }
            if failure.code.is_some_and(|code| TABLE_ONLY.contains(&code)) {
                stopped.get_or_insert(failure);
                continue;
            }
            return Err(RunError::Extraction(failure));
        }
    }
    match stopped {
        Some(failure) => Err(RunError::Extraction(failure)),
        None => Ok(None),
    }
}

/// Why the token `engines` is set: `true` when the run was cancelled by `cancel`, the
/// wall-time limit stop when the deadline set it, and `false` when it is not set.
pub(super) fn halted(
    (cancel, engines): (&CancelToken, &CancelToken),
    meter: &Meter<'_>,
) -> Result<bool, RunError> {
    if cancel.is_cancelled() {
        return Ok(true);
    }
    if engines.is_cancelled() {
        meter.check_time().map_err(RunError::Limit)?;
        return Ok(true);
    }
    Ok(false)
}

/// Tells `events` how the job of `done` ended, and what its tests found.
fn tell(done: &Done<'_>, events: &mut dyn StepEvents) {
    if let Job::Compute(step) = &done.job {
        events.finished(step, &ended(&done.ended));
    }
    for record in &done.records {
        events.tested(record);
    }
}

/// How the step that sent `done` ended, for its event.
fn ended(done: &Result<Option<Ran>, RunError>) -> StepEnd {
    match done {
        Ok(Some(ran)) => StepEnd {
            succeeded: true,
            rows: ran.copied.rows,
            bytes: ran.copied.bytes,
        },
        Ok(None) | Err(_) => StepEnd {
            succeeded: false,
            rows: 0,
            bytes: 0,
        },
    }
}
