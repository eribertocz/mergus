//! Step 1 of stage 6: the tests of the candidates, then the schema gate, both before any
//! commit (MG-REQ-0811, MG-REQ-0720.2).

use mergus_plan::StepFailure;
use mergus_project::Rule;
use mergus_quality::Gate;

use super::error::{PublicationStep, PublishError};
use super::results::GoldTable;
use super::stage::{PublicationChecks, Stage6, Stop, proceed};

/// Step 1: the tests, then the schema gate, blocking before any commit (MG-REQ-0720.2).
pub(super) fn step1(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    tables: &mut [GoldTable<'_>],
) -> Result<(), Stop> {
    let gate = checks
        .run_tests()
        .map_err(PublishError::check(PublicationStep::Tests))?;
    gated(stage, &gate, tables)?;
    proceed(stage)?;
    let blocked = checks
        .check_schema()
        .map_err(PublishError::check(PublicationStep::Tests))?;
    if !blocked.is_empty() {
        return Err(PublishError::SchemaGate(blocked).into());
    }
    Ok(())
}

/// Step 1, decided: a failing blocking test stops the run with [`Gate::code`] and the manifest
/// that stays visible (MG-REQ-0803, MG-REQ-0816); otherwise each tested table carries the
/// counts of its tests, whose status [`qualities`] sets.
fn gated(
    stage: &Stage6<'_>,
    gate: &Gate,
    tables: &mut [GoldTable<'_>],
) -> Result<(), PublishError> {
    let visible = stage.previous.map(|previous| previous.id().as_str());
    if let Some(failure) = blocked(gate, visible) {
        return Err(PublishError::Check {
            step: PublicationStep::Tests,
            failure,
        });
    }
    for table in tables {
        if let Some(tally) = gate.tally(&table.model) {
            table.entry.quality.passed = i64::from(tally.passed);
            table.entry.quality.warned = i64::from(tally.warned);
            table.entry.quality.failed = i64::from(tally.failed);
        }
    }
    Ok(())
}

/// The failure of the first model whose blocking test failed in `gate`, naming the
/// manifest `visible` that stays visible (MG-REQ-0816); `None` when nothing blocks.
pub(crate) fn blocked(gate: &Gate, visible: Option<&str>) -> Option<StepFailure> {
    let first = gate.failures().next()?;
    Some(StepFailure {
        rule: gate.rule().map(str::to_owned),
        name: first.model.clone(),
        code: Some(Rule::T206.code()),
        message: gate.message(visible)?,
    })
}
