//! The tests of a run: which results it tests, those stage 5 tests, and the rows of the models
//! they name (MG-REQ-0803.3, MG-REQ-0803.4).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{Adopted, Run, RunError};
use mergus_plan::Plan;
use mergus_project::ReadProject;
use mergus_publish::{PublishTarget, ResultPorts, StageTests, TestPlan, published_results};

use super::of_run;
use super::upstream::Files;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::publication::{self, Origin};
use crate::run::Ports;
use crate::work::Context;

/// Where a run publishes, and what it is built from.
#[derive(Clone, Copy)]
pub(super) struct Publishing<'s> {
    /// The gold it publishes into; `None` when it publishes nothing.
    target: Option<&'s PublishTarget>,
    origin: &'s Origin,
    /// The `prod` manifest it reuses.
    prod: Option<&'s MergusManifest>,
}

impl<'s> Publishing<'s> {
    /// Where a run of `origin` publishes: `target`, and the `prod` manifest it reuses.
    pub(super) fn new(
        target: Option<&'s PublishTarget>,
        origin: &'s Origin,
        prod: Option<&'s MergusManifest>,
    ) -> Self {
        Self {
            target,
            origin,
            prod,
        }
    }

    /// The tests of the run of `read`; or the diagnostics of a current manifest that cannot be
    /// read.
    pub(super) fn tests(
        &self,
        ports: &Ports<'_>,
        read: &ReadProject,
    ) -> Result<TestPlan, Vec<Diagnostic>> {
        TestPlan::read(ports.files, read, self.target, ports.env)
            .map_err(|error| publication::failed(&error))
    }

    /// Whether the run of `plan` publishes.
    pub(super) fn publishes(&self, plan: &Plan) -> bool {
        self.target.is_some() && !self.withholds(plan)
    }

    /// `tests` for `plan`: those of a run that publishes nothing when it withholds it.
    pub(super) fn of_plan(&self, tests: &TestPlan, plan: &Plan) -> TestPlan {
        let tests = tests.clone();
        if self.withholds(plan) {
            return tests.withheld();
        }
        tests
    }

    /// Whether the run publishes nothing of `plan` (MG-REQ-1203.5).
    fn withholds(&self, plan: &Plan) -> bool {
        publication::withheld(plan, self.prod.is_some(), self.origin)
    }

    /// The fingerprint of each result kept in work that stage 6 of `plan` reads
    /// (MG-REQ-0707.1).
    pub(super) fn reads(
        &self,
        ports: &Ports<'_>,
        read: &ReadProject,
        plan: &Plan,
    ) -> BTreeSet<String> {
        match self.target {
            Some(target) if self.publishes(plan) => {
                let origin = self.origin;
                let start = (self.prod, origin.shares_prod, origin.every.as_ref());
                published_results(ports.files, (read, plan), target, ports.env, start)
            }
            _ => BTreeSet::new(),
        }
    }
}

/// The tests stage 5 runs on the results of `plan`, made of `read`, with the key of the
/// pseudonyms of their samples; or the diagnostic of one that cannot be read.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a defect of Mergus.
pub(super) fn of_stage5<'a>(
    context: &Context<'a>,
    (read, plan): (&ReadProject, &Plan),
    tests: &TestPlan,
) -> Result<Result<StageTests<'a>, Diagnostic>, CliError> {
    let ports = ResultPorts {
        files: context.ports.files,
        database: context.database,
        parser: context.ports.sql_parser,
        clock: context.ports.clock,
        pii_key: publication::pii_key(context.ports, read),
    };
    match StageTests::new(ports, read, plan, tests) {
        Ok(tests) => Ok(Ok(tests)),
        Err(failure) => of_run(&RunError::Step(failure)).map(Err),
    }
}

/// The result file of each model of `named`: the one `adopted` pins, else its candidate.
pub(super) fn files(cycle: &Run<'_>, adopted: &Adopted<'_>, named: &BTreeSet<String>) -> Files {
    let mut files: Files = named
        .iter()
        .filter_map(|model| Some((model.clone(), adopted.pinned().get(model)?.clone())))
        .collect();
    for step in &adopted.plan().document().steps {
        let (named, pinned) = (named.contains(&step.model), files.contains_key(&step.model));
        if named && !pinned {
            files.insert(step.model.clone(), cycle.result(&step.fingerprint));
        }
    }
    files
}
