//! The results whose blocking tests stage 6 runs: until they pass, only a plan whose own stage 6
//! tests them takes them (MG-REQ-0803.3).

use std::collections::BTreeSet;
use std::path::Path;

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, Storage};
use mergus_ports::{FileSystem, PortError};
use mergus_project::Configuration;
use mergus_publish::JudgedResults;

use super::candidate::Candidates;
use super::owners::discard;
use super::{Run, RunError};
use crate::reuse::{mixed_run, shares_prod_gold};

/// The folder of a candidate with one file per model whose blocking tests are left to stage 6
/// and did not pass on it yet: two models with the same fingerprint have one candidate. One of
/// an earlier version of Mergus has none, and counts as proved.
const UNPROVED: &str = "unproved";

/// The fingerprints of the results in work that a plan may take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Those no blocking test waits for.
    pub proved: BTreeSet<String>,
    /// Those whose blocking tests did not run yet: their run failed before its stage 6.
    pub unproved: BTreeSet<String>,
}

impl Found {
    /// The plan that `make` gives for the results it may take: the unproved ones too when stage
    /// 6 of the run of that plan, which publishes when `publishes` says so, tests each one it
    /// takes; else only the proved ones.
    ///
    /// # Errors
    ///
    /// Fails as `make`.
    pub fn plan<E>(
        &self,
        publishes: impl Fn(&Plan) -> bool,
        make: impl Fn(&BTreeSet<String>) -> Result<Plan, E>,
    ) -> Result<Plan, E> {
        if self.unproved.is_empty() {
            return make(&self.proved);
        }
        let plan = make(&self.proved.union(&self.unproved).cloned().collect())?;
        let tested = |model: &str| plan.storage(model) == Some(Storage::Published);
        let steps = plan.document().steps.iter();
        let mut taken = steps
            .filter(|step| step.action == StepAction::Skip)
            .filter(|step| self.unproved.contains(&step.fingerprint))
            .peekable();
        if taken.peek().is_none() || publishes(&plan) && taken.all(|step| tested(&step.model)) {
            return Ok(plan);
        }
        make(&self.proved)
    }
}

/// Whether the run of `plan` in `environment` of `configuration`, that of every environment,
/// publishes: it has a gold, and is no [`crate::MixedRun`] unless that gold is `prod`'s
/// (MG-REQ-0719.5, MG-REQ-1203.5).
#[must_use]
pub fn publishes(configuration: &Configuration, environment: &str, plan: &Plan) -> bool {
    let Ok(selected) = configuration.for_environment(environment) else {
        return false;
    };
    let zones = zone_storage(&selected);
    zones.iter().any(|storage| storage.zone == Zone::Gold)
        && (shares_prod_gold(configuration, environment) || mixed_run(plan).is_none())
}

impl Run<'_> {
    /// The results in work when the run started.
    #[must_use]
    pub fn found(&self) -> &Found {
        &self.found
    }

    /// The fingerprints of the results a run of the project at `root` that starts now would find
    /// in work, deleting nothing and taking no lock: what makes a plan the one of that run
    /// (MG-REQ-0712). No row is read, so a result whose rows were damaged counts
    /// (MG-REQ-0707.1).
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Work`] when the work zone cannot be read.
    pub fn results(files: &dyn FileSystem, root: &Path) -> Result<Found, RunError> {
        let candidates = Candidates::new(files, root, root);
        candidates.found(candidates.opening()?)
    }
}

impl Candidates<'_> {
    /// `fingerprints` split in those whose blocking tests passed and the others.
    pub(super) fn found(&self, fingerprints: BTreeSet<String>) -> Result<Found, RunError> {
        let mut found = Found::default();
        for fingerprint in fingerprints {
            if self.is_unproved(&fingerprint)? {
                found.unproved.insert(fingerprint);
            } else {
                found.proved.insert(fingerprint);
            }
        }
        Ok(found)
    }

    /// Whether the blocking tests of a model of the candidate of `fingerprint` did not pass yet.
    pub(super) fn is_unproved(&self, fingerprint: &str) -> Result<bool, RunError> {
        let marks = self.dir(fingerprint).join(UNPROVED);
        match self.files.list_dir(&marks) {
            Ok(models) => Ok(!models.is_empty()),
            Err(PortError::NotFound(_)) => Ok(false),
            Err(error) => Err(RunError::work(self.root, &marks, &error)),
        }
    }

    /// Whether those of `model` did not.
    pub(super) fn awaits(&self, fingerprint: &str, model: &str) -> Result<bool, RunError> {
        let mark = self.dir(fingerprint).join(UNPROVED).join(model);
        self.files.exists(&mark).map_err(self.failed(&mark))
    }

    /// Marks the candidate in `dir`: stage 6 runs the blocking tests of `model` on it.
    pub(super) fn mark(&self, dir: &Path, model: &str) -> Result<(), RunError> {
        let marks = dir.join(UNPROVED);
        self.files
            .create_dir_all(&marks)
            .map_err(self.failed(&marks))?;
        let mark = marks.join(model);
        self.files.write(&mark, b"").map_err(self.failed(&mark))
    }

    /// Records that the candidate of `fingerprint` passed the blocking tests of `model`.
    pub(super) fn prove(&self, fingerprint: &str, model: &str) -> Result<(), RunError> {
        let mark = self.dir(fingerprint).join(UNPROVED).join(model);
        match self.files.remove_file(&mark) {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(RunError::work(self.root, &mark, &error)),
        }
    }
}

/// Records what stage 6 of the run `run_id`, of the scratch directory `scratch`, of the project at
/// `root` said of its results: a plan may take those that passed, and no later one takes those
/// that failed (MG-REQ-0803.3).
///
/// # Errors
///
/// Fails with [`RunError::Work`] when one cannot be recorded, deleted or marked.
pub fn judge_results(
    files: &dyn FileSystem,
    root: &Path,
    (run_id, scratch): (&str, &Path),
    judged: &JudgedResults<'_>,
) -> Result<(), RunError> {
    let candidates = Candidates::new(files, root, scratch);
    for (fingerprint, model) in &judged.passed {
        candidates.prove(fingerprint, model)?;
    }
    discard(&candidates, run_id, judged.failed.iter().copied())
}
