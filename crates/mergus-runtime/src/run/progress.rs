//! The progress of the computed steps of stage 5: which ones can start, what each one that
//! ended leaves to its readers, and which tests still wait (MG-REQ-0704, MG-REQ-0803.4).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_quality::BLOCKED;

use super::copy::Copied;
use super::result_tests::TestOrder;
use super::{Executed, RunError};

/// The progress of the computed steps.
pub(super) struct Progress<'p> {
    pub(super) pending: Vec<&'p Step>,
    pub(super) finished: BTreeSet<String>,
    pub(super) results: BTreeMap<String, PathBuf>,
    pub(super) rows: BTreeMap<String, u64>,
    pub(super) running: usize,
    /// Each failure by the position of its step in the plan.
    pub(super) failures: BTreeMap<usize, RunError>,
    pub(super) cancelled: bool,
    /// The models each step waits for, for its tests.
    pub(super) order: TestOrder,
    /// The steps computed whose last tests wait for a model that reads them.
    pub(super) waiting: Vec<(&'p Step, Copied)>,
}

/// The work of one thread of stage 5.
#[derive(Clone, Debug)]
pub(super) enum Job<'p> {
    /// A step is computed, and tested.
    Compute(&'p Step),
    /// The last tests of a step computed before run, and its result is kept.
    Last(&'p Step, Copied),
}

impl<'p> Job<'p> {
    /// Its step.
    pub(super) fn step(&self) -> &'p Step {
        match self {
            Self::Compute(step) | Self::Last(step, _) => step,
        }
    }
}

/// What a job that ended well leaves.
#[derive(Clone, Debug)]
pub(super) struct Ran {
    /// The rows of the step.
    pub(super) copied: Copied,
    /// The file its readers read: its candidate, or its rows while tests of it wait.
    pub(super) result: PathBuf,
    /// Whether tests of it wait.
    pub(super) waits: bool,
}

impl<'p> Progress<'p> {
    /// The next job that can start: the last tests of a step once every model they name has
    /// finished, else the first pending step, in plan order, whose planned inputs, and the
    /// models its tests name that go first, have all finished.
    pub(super) fn next_ready(&mut self, planned: &BTreeSet<&str>) -> Option<Job<'p>> {
        let finished = |models: Option<&BTreeSet<String>>| {
            models.is_none_or(|models| models.is_subset(&self.finished))
        };
        let last = self
            .waiting
            .iter()
            .position(|(step, _)| finished(self.order.later.get(&step.model)));
        if let Some(position) = last {
            let (step, copied) = self.waiting.remove(position);
            return Some(Job::Last(step, copied));
        }
        let position = self.pending.iter().position(|step| {
            finished(self.order.first.get(&step.model))
                && step.inputs.iter().all(|input| {
                    input == &step.model
                        || !planned.contains(input.as_str())
                        || self.finished.contains(input)
                })
        })?;
        Some(Job::Compute(self.pending.remove(position)))
    }

    /// The result files of the models of `names` that have one.
    pub(super) fn results_of<'n>(
        &self,
        names: impl IntoIterator<Item = &'n String>,
    ) -> BTreeMap<String, PathBuf> {
        let names = names.into_iter();
        names
            .filter_map(|name| Some((name.clone(), self.results.get(name)?.clone())))
            .collect()
    }

    /// Records what the job of `step` did.
    pub(super) fn record(
        &mut self,
        steps: &[Step],
        step: &'p Step,
        done: Result<Option<Ran>, RunError>,
    ) {
        self.running -= 1;
        match done {
            Ok(Some(ran)) => {
                self.results.insert(step.model.clone(), ran.result);
                self.rows.insert(step.model.clone(), ran.copied.rows);
                self.finished.insert(step.model.clone());
                if ran.waits {
                    self.waiting.push((step, ran.copied));
                }
            }
            Ok(None) => self.cancelled = true,
            Err(error) => {
                let position = steps.iter().position(|other| other.model == step.model);
                self.failures.insert(position.unwrap_or(usize::MAX), error);
            }
        }
    }

    /// The fingerprints of the steps of `steps` that a blocking test failed.
    pub(super) fn blocked<'s>(&self, steps: &'s [Step]) -> Vec<&'s String> {
        let failures = self.failures.iter();
        failures
            .filter(|(_, failure)| {
                matches!(failure, RunError::Step(failure) if failure.code == Some(BLOCKED))
            })
            .filter_map(|(position, _)| steps.get(*position))
            .map(|step| &step.fingerprint)
            .collect()
    }

    /// How stage 5 ended: the failure of the first step in plan order, so the same failures
    /// always give the same error (MG-REQ-0005), else cancelled, else finished.
    pub(super) fn end(mut self) -> Result<Executed, RunError> {
        if let Some((_, failure)) = self.failures.pop_first() {
            return Err(failure);
        }
        if self.cancelled {
            return Ok(Executed::Cancelled);
        }
        let waiting = self.waiting.first().map(|(step, _)| step);
        if let Some(step) = self.pending.first().or(waiting) {
            return Err(RunError::Unordered(step.model.clone()));
        }
        Ok(Executed::Finished { rows: self.rows })
    }
}
