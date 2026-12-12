//! What the run report takes from the plan and stage 4 of a run (MG-REQ-1106.3,
//! MG-REQ-1106.4); the journal gives the rest.

use mergus_contracts::generated::mergus_plan_v1::{
    BoundaryTransport as PlanTransport, Step, StepAction,
};
use mergus_contracts::generated::mergus_run_report_v1::{
    Boundary, BoundaryTransport, Gate, GateStatus, Model, ModelAction, Period,
};
use mergus_plan::{GateReport, GateResult, Plan};

use crate::output::Output;

/// Keeps the plan `plan` for the run report of `output` (MG-REQ-1106.2, MG-REQ-1106.3).
pub(crate) fn keep_plan(output: &mut Output<'_>, plan: &Plan) {
    output.planned(|planned| {
        planned.plan_id = Some(plan.plan_id().to_owned());
        planned.models = models(plan);
    });
}

/// One object per step of `plan`, in plan order, without `rows` and `duration_ms`.
fn models(plan: &Plan) -> Vec<Model> {
    plan.document().steps.iter().map(model).collect()
}

/// The report object of `step`: `skip` as planned, `incremental` for a computed step with
/// an incremental refresh and its periods, `full` otherwise (MG-REQ-1106.3).
fn model(step: &Step) -> Model {
    let action = match (step.action, &step.incremental) {
        (StepAction::Skip, _) => ModelAction::Skip,
        (StepAction::Compute, Some(_)) => ModelAction::Incremental,
        (StepAction::Compute, None) => ModelAction::Full,
    };
    let periods = match action {
        ModelAction::Incremental => step
            .periods
            .iter()
            .flatten()
            .map(|period| Period {
                start: period.start.clone(),
                end: period.end.clone(),
            })
            .collect(),
        ModelAction::Skip | ModelAction::Full => Vec::new(),
    };
    let boundaries = step
        .boundaries
        .iter()
        .flatten()
        .map(|boundary| Boundary {
            from: boundary.from,
            to: boundary.to,
            columns: boundary.columns.clone(),
            transport: match boundary.transport {
                PlanTransport::Arrow => BoundaryTransport::Arrow,
                PlanTransport::Parquet => BoundaryTransport::Parquet,
            },
        })
        .collect();
    Model {
        model: step.model.clone(),
        action,
        periods,
        rows: None,
        duration_ms: None,
        boundaries,
    }
}

/// One object per gate stage 4 checked, in the order of its table; a gate not applicable yet
/// or checked in stage 6 was not checked here (MG-REQ-1106.4).
pub(crate) fn gates(report: &GateReport) -> Vec<Gate> {
    report
        .results()
        .iter()
        .filter_map(|(gate, result)| {
            let status = match result {
                GateResult::Passed => GateStatus::Passed,
                GateResult::Blocked(_) => GateStatus::Blocked,
                GateResult::NotApplicable { .. } | GateResult::InStage6 => return None,
            };
            Some(Gate {
                gate: gate.name().to_owned(),
                status,
            })
        })
        .collect()
}
