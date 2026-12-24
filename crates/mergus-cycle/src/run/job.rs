//! What one thread of stage 5 does: a step computed, tested and kept as a candidate
//! (MG-REQ-0704, MG-REQ-0803.3), or its last tests (MG-REQ-0803.4).

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_plan::StepFailure;
use mergus_ports::SessionLimit;
use mergus_publish::{ResultRecord, TestedResult};

use super::copy::{Copied, copy_result};
use super::execute::{Stage, halted};
use super::progress::{Job, Ran};
use super::work::step_scratch;
use super::{ModelWork, RunError, StepContext};

/// What the thread of one job sends back.
pub(super) struct Done<'p> {
    /// The job.
    pub(super) job: Job<'p>,
    /// The outputs of the tests it ran, even when one failed it.
    pub(super) records: Vec<ResultRecord>,
    /// What it leaves: `None` when the token was set.
    pub(super) ended: Result<Option<Ran>, RunError>,
}

/// What one job runs on.
pub(super) struct JobInputs<'j> {
    /// The work of its model.
    pub(super) work: Option<&'j dyn ModelWork>,
    /// The result files of the inputs of its step.
    pub(super) inputs: BTreeMap<String, PathBuf>,
    /// Those of the models its tests name.
    pub(super) named: BTreeMap<String, PathBuf>,
    /// The models its tests name that are computed after it.
    pub(super) later: BTreeSet<String>,
    /// The snapshot of raw.
    pub(super) snapshot: Option<i64>,
    /// The limit of each DuckDB session of its model and of its tests (MG-REQ-0716).
    pub(super) session: Option<SessionLimit>,
}

impl Stage<'_> {
    /// Runs `job` on `given`, its panic turned into [`RunError::Panicked`] so that the run
    /// never waits for it.
    pub(super) fn guarded<'p>(&self, job: Job<'p>, given: &JobInputs<'_>) -> Done<'p> {
        let mut records = Vec::new();
        let model = &job.step().model;
        let run = || {
            let work = given.work.ok_or_else(|| RunError::NoWork(model.clone()))?;
            match &job {
                Job::Compute(step) => self.run_step(step, work, given, &mut records),
                Job::Last(step, copied) => self.last(step, work, (given, copied), &mut records),
            }
        };
        let ended = panic::catch_unwind(AssertUnwindSafe(run))
            .unwrap_or_else(|_| Err(RunError::Panicked(model.clone())));
        Done {
            job,
            records,
            ended,
        }
    }

    /// Runs one computed step: checks the token, runs its work into its scratch directory,
    /// then copies the rows into its candidate's temporary result, checking the token
    /// between batches, tests them and keeps them, or leaves them to its last tests. `None`
    /// means the token was set.
    fn run_step(
        &self,
        step: &Step,
        work: &dyn ModelWork,
        given: &JobInputs<'_>,
        records: &mut Vec<ResultRecord>,
    ) -> Result<Option<Ran>, RunError> {
        if self.cancel.is_cancelled() {
            return Ok(None);
        }
        self.meter.check_time().map_err(RunError::Limit)?;
        let limit = self.model_wall_times.get(&step.model).copied();
        let watch = self.meter.step_watch(&step.model, limit);
        let scratch = step_scratch(self.files, (self.root, self.scratch), &step.model)?;
        let output = scratch.join(mergus_publish::RESULT);
        let context = self.context(step, given, (&scratch, &output));
        if let Err(failure) = work.run(&context) {
            // A step stopped by the token (a Polars child killed, a DuckDB statement
            // interrupted) ends the run cancelled (MG-REQ-0708) or at its wall time (0718).
            return self.failed(failure);
        }
        self.candidates.start(&step.model)?;
        let target = self.candidates.result_temporary(&step.model);
        let failed = |error| RunError::work(self.root, &target, &error);
        let copied = copy_result(
            self.files,
            &output,
            &target,
            self.engines,
            (self.meter, &watch),
            failed,
        )?;
        let Some(copied) = copied else {
            return halted((self.cancel, self.engines), self.meter).map(|_| None);
        };
        if let Err(failure) = self.test((given, false), &context, records) {
            return self.failed(failure);
        }
        if given.later.is_empty() {
            return self.keep(step, work, &context, copied);
        }
        Ok(Some(Ran {
            copied,
            result: output,
            waits: true,
        }))
    }

    /// Runs the last tests of `step`, computed before with the rows `copied`, once the models
    /// they name have finished, and keeps its result (MG-REQ-0803.4).
    fn last(
        &self,
        step: &Step,
        work: &dyn ModelWork,
        (given, copied): (&JobInputs<'_>, &Copied),
        records: &mut Vec<ResultRecord>,
    ) -> Result<Option<Ran>, RunError> {
        let scratch = step_scratch(self.files, (self.root, self.scratch), &step.model)?;
        let output = scratch.join(mergus_publish::RESULT);
        let context = self.context(step, given, (&scratch, &output));
        if let Err(failure) = self.test((given, true), &context, records) {
            return self.failed(failure);
        }
        self.keep(step, work, &context, copied.clone())
    }

    /// What the work of `step` sees on `given`, with its scratch directory and its output.
    fn context<'c>(
        &'c self,
        step: &'c Step,
        given: &'c JobInputs<'_>,
        (scratch, output): (&'c Path, &'c Path),
    ) -> StepContext<'c> {
        StepContext {
            model: &step.model,
            inputs: &given.inputs,
            output,
            scratch,
            cancel: self.engines,
            raw_snapshot: given.snapshot,
            session: given.session,
        }
    }

    /// How a step whose engine or tests ended with `failure` ends: cancelled or stopped by a
    /// limit when the token stopped it, else failed.
    fn failed(&self, failure: StepFailure) -> Result<Option<Ran>, RunError> {
        if halted((self.cancel, self.engines), self.meter)? {
            return Ok(None);
        }
        Err(RunError::Step(failure))
    }

    /// Runs the tests of the output of `context` that are due: the `last` ones or the others.
    /// A blocking one that failed fails the step (MG-REQ-0803.3).
    fn test(
        &self,
        (given, last): (&JobInputs<'_>, bool),
        context: &StepContext<'_>,
        records: &mut Vec<ResultRecord>,
    ) -> Result<(), StepFailure> {
        let Some(tests) = self.tests else {
            return Ok(());
        };
        let verdict = tests.run(&TestedResult {
            model: context.model,
            rows: context.output,
            named: &given.named,
            later: &given.later,
            last,
            cancel: context.cancel,
            session: context.session,
        })?;
        records.extend(verdict.records);
        verdict.blocked.map_or(Ok(()), Err)
    }

    /// Keeps the rows `copied` of `step`, which passed its tests: where `work` stores them, and
    /// as its candidate, a result available to the next runs.
    fn keep(
        &self,
        step: &Step,
        work: &dyn ModelWork,
        context: &StepContext<'_>,
        copied: Copied,
    ) -> Result<Option<Ran>, RunError> {
        if let Err(failure) = work.keep(context) {
            return self.failed(failure);
        }
        let left = self.tests.is_some_and(|tests| tests.left(&step.model));
        let candidate = (step.model.as_str(), step.fingerprint.as_str(), left);
        self.candidates.complete(candidate, self.run_id, &copied)?;
        Ok(Some(Ran {
            copied,
            result: self.candidates.result(&step.fingerprint),
            waits: false,
        }))
    }
}
