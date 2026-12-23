//! The tests of a run: which results it tests, those stage 5 tests, and the rows of the models
//! they name (MG-REQ-0803.3, MG-REQ-0803.4).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mergus_plan::Plan;
use mergus_runtime::{
    Adopted, PublishTarget, ReadProject, ResultPorts, Run, RunError, StageTests, TestPlan,
};

use super::of_run;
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
    /// Whether it reuses a `prod` manifest.
    prod: bool,
}

impl<'s> Publishing<'s> {
    /// Where a run of `origin` publishes: `target`, and whether it reuses a `prod` manifest.
    pub(super) fn new(target: Option<&'s PublishTarget>, origin: &'s Origin, prod: bool) -> Self {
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
        self.target.is_some() && !publication::withheld(plan, self.prod, self.origin)
    }

    /// `tests` for `plan`: those of a run that publishes nothing when it withholds it.
    pub(super) fn of_plan(&self, tests: &TestPlan, plan: &Plan) -> TestPlan {
        let tests = tests.clone();
        if publication::withheld(plan, self.prod, self.origin) {
            return tests.withheld();
        }
        tests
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
pub(super) fn files(
    cycle: &Run<'_>,
    adopted: &Adopted<'_>,
    named: &BTreeSet<String>,
) -> BTreeMap<String, PathBuf> {
    let mut files: BTreeMap<String, PathBuf> = named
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
