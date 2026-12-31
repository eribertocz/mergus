//! The tests of a run: which results it tests, those stage 5 tests, and the rows of the models
//! they name (MG-REQ-0803.3, MG-REQ-0803.4).

use std::collections::BTreeSet;

use mergus_plan::{Plan, PlanRequest};
use mergus_publish::{ResultPorts, StageTests, TestPlan, published_results};

use super::Stage;
use crate::planning::Files;
use crate::{Adopted, Reuse, RunError, Stop, publication_diagnostics, shares_prod_gold};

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
    if withholds(stage, plan) {
        return tests.clone().withheld();
    }
    tests.clone()
}

/// Whether the run of `stage` publishes nothing of `plan` (MG-REQ-1203.5).
fn withholds(stage: &Stage<'_, '_>, plan: &Plan) -> bool {
    let environment = stage.context.ports.env;
    let withheld = |reuse: &Reuse<'_>| reuse.withheld(environment, plan);
    stage.reuse.and_then(withheld).is_some()
}

/// Whether the run of `stage` publishes `plan`.
pub(super) fn publishes(stage: &Stage<'_, '_>, plan: &Plan) -> bool {
    stage.target.is_some() && !withholds(stage, plan)
}

/// The fingerprint of each result kept in work that stage 6 of `plan` reads (MG-REQ-0707.1).
pub(super) fn published(stage: &Stage<'_, '_>, plan: &Plan) -> BTreeSet<String> {
    let ports = &stage.context.ports;
    match stage.target {
        Some(target) if publishes(stage, plan) => {
            let shares_prod = shares_prod_gold(stage.every, ports.env);
            let start = (stage.reuse.map(Reuse::prod), shares_prod);
            published_results(ports.files, (stage.read, plan), target, ports.env, start)
        }
        _ => BTreeSet::new(),
    }
}

/// The models whose result stage 6 of `plan`, made of `request`, writes from the store, since work
/// has none of its fingerprint (MG-REQ-0531.2).
pub(super) fn held(stage: &Stage<'_, '_>, plan: &Plan, request: &PlanRequest) -> BTreeSet<String> {
    let written = published(stage, plan);
    let steps = plan.document().steps.iter();
    steps
        .filter(|step| written.contains(&step.fingerprint))
        .filter(|step| !request.available.contains(&step.fingerprint))
        .map(|step| step.model.clone())
        .collect()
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
) -> Files {
    let steps = adopted.plan().document().steps.iter();
    let candidates = steps
        .filter(|step| named.contains(&step.model))
        .map(|step| (step.model.clone(), stage.cycle.result(&step.fingerprint)));
    let mut files: Files = candidates.collect();
    let pinned = adopted.pinned().iter();
    files.extend(
        pinned
            .filter(|(model, _)| named.contains(*model))
            .map(|(model, file)| (model.clone(), file.clone())),
    );
    files
}
