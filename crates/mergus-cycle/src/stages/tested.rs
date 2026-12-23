//! The tests of a run: which results it tests, those stage 5 tests, and the rows of the models
//! they name (MG-REQ-0803.3, MG-REQ-0803.4).

use std::collections::BTreeSet;

use mergus_plan::Plan;
use mergus_publish::{ResultPorts, StageTests, TestPlan};

use super::Stage;
use crate::planning::Left;
use crate::{Adopted, RunError, Stop, publication_diagnostics};

/// Every test of the run of `stage`.
///
/// # Errors
///
/// Stops with why the current manifest cannot be read.
pub(super) fn of_run(stage: &Stage<'_, '_>) -> Result<TestPlan, Stop> {
    let ports = &stage.context.ports;
    TestPlan::read(ports.files, stage.read, stage.target, ports.env)
        .map_err(|error| publication_diagnostics(&error).into())
}

/// Those of `tests` that the run of `plan` has: when it publishes nothing because it reuses
/// `prod` entries and computes gold models, those of a run that does not publish.
pub(super) fn of_plan(stage: &Stage<'_, '_>, tests: &TestPlan, plan: &Plan) -> TestPlan {
    let environment = stage.context.ports.env;
    let withheld = stage
        .reuse
        .and_then(|reuse| reuse.withheld(environment, plan));
    match withheld {
        Some(_) => tests.clone().withheld(),
        None => tests.clone(),
    }
}

/// Those of `tests` that stage 5 runs on the results of `plan`, with the key of the pseudonyms of
/// their samples.
///
/// # Errors
///
/// Stops with why one cannot be read.
pub(super) fn of_stage5<'a>(
    stage: &Stage<'_, 'a>,
    plan: &Plan,
    tests: &TestPlan,
) -> Result<StageTests<'a>, Stop> {
    let context = stage.context;
    let ports = ResultPorts {
        files: context.ports.files,
        database: context.database,
        parser: context.ports.sql_parser,
        clock: context.ports.clock,
        pii_key: context.ports.pii_key(stage.read),
    };
    StageTests::new(ports, stage.read, plan, tests).map_err(|error| RunError::Step(error).into())
}

/// The result file of each model of `named`: the one `adopted` pins, else its candidate.
pub(super) fn files(
    stage: &Stage<'_, '_>,
    adopted: &Adopted<'_>,
    named: &BTreeSet<String>,
) -> Left {
    let steps = adopted.plan().document().steps.iter();
    let candidates = steps
        .filter(|step| named.contains(&step.model))
        .map(|step| (step.model.clone(), stage.cycle.result(&step.fingerprint)));
    let mut files: Left = candidates.collect();
    let pinned = adopted.pinned().iter();
    files.extend(
        pinned
            .filter(|(model, _)| named.contains(*model))
            .map(|(model, file)| (model.clone(), file.clone())),
    );
    files
}
