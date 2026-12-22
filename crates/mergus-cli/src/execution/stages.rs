//! Stages 2 to 5 of a run inside its run cycle: the plan, the gates, the inputs, the work and
//! its execution (MG-REQ-0710.1, MG-REQ-0704).

use mergus_plan::{Plan, PlanError, PlanRequest};
use mergus_runtime::{Executed, ReadProject, Run, RunError, plan_project};

use super::reuse::{Reuse, adopt};
use super::{finish, gates};
use crate::detector;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::inputs::run_inputs;
use crate::models::Project;
use crate::numbering::lines;
use crate::output::Output;
use crate::pii;
use crate::planning::{refresh_diagnostics, steps};
use crate::run_report;
use crate::step_events::{Events, engines};
use crate::work::{Context, work};

/// The `ops.loads` rows of the loads of a run.
pub(super) type Loads = Vec<serde_json::Map<String, serde_json::Value>>;

/// How stages 2 to 5 ended.
pub(super) enum Staged {
    /// Stages 2 to 4 refused the run, with these diagnostics; nothing was executed.
    Refused(Vec<Diagnostic>),
    /// Stage 5 ran the plan, with this outcome, the warnings of the columns the PII detector
    /// held (MG-REQ-0406.2) and of very late rows (MG-REQ-0420.2), and the `ops.loads` rows of
    /// its loads (MG-REQ-1102.2).
    Ran(
        Box<Plan>,
        Result<Executed, RunError>,
        Vec<Diagnostic>,
        Loads,
    ),
}

/// The context of stages 2 to 5: the run's work context, its cycle, which the caller
/// finishes, and what it reuses from `prod`.
pub(super) type StageContext<'s, 'a> = (&'s Context<'a>, &'s Run<'a>, Option<&'s Reuse<'s>>);

/// Stages 2 to 5 inside the run cycle of `stage`, which the caller finishes. In an
/// environment other than `prod`, a plan that would write a table of the current `prod`
/// manifest stops before stage 5 (MG-REQ-1202.2), and each reused model that a computed
/// step reads is read pinned from `prod` (MG-REQ-1203.2).
pub(super) fn stages(
    (context, cycle, reuse): StageContext<'_, '_>,
    project: &Project,
    read: &ReadProject,
    request: &PlanRequest,
    output: &mut Output<'_>,
) -> Result<Staged, CliError> {
    let plan = match plan(project, read, request, cycle, output)? {
        Ok(plan) => plan,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    if let Some(diagnostic) = reuse.and_then(|reuse| reuse.shared_write(&plan)) {
        return Ok(Staged::Refused(vec![diagnostic]));
    }
    let pii = match pii::of_read(context.ports.sql_parser, read)? {
        Ok(pii) => pii,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let cleared = match gates::gates(read, &pii, output)? {
        Ok(cleared) => cleared,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let inputs = match run_inputs(context, read, &plan)? {
        Ok(inputs) => inputs,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let (mut work, numbered) = match work(context, read, &plan, &inputs)? {
        Ok(work) => work,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    let adopted = match adopt(context, cycle, reuse, &plan)? {
        Ok(adopted) => adopted,
        Err(diagnostics) => return Ok(Staged::Refused(diagnostics)),
    };
    output.plan_ready(steps(&plan))?;
    output.report(&lines(&numbered))?;
    let engines = engines(read);
    let mut events = Events::new(output, &engines);
    let outcome = cycle.execute_with_events(&adopted, &cleared, &mut work, &mut events);
    events.end()?;
    let loads = finish::journal_loads(output, &inputs)?;
    let (lines, late) = detector::loads(&inputs.reported());
    output.report(&lines)?;
    let (passed, mut held) = detector::report(&inputs.detected());
    output.report(&passed)?;
    held.extend(late);
    Ok(Staged::Ran(Box::new(plan), outcome, held, loads))
}

/// Stage 3: the plan of `request`, kept for the run report (MG-REQ-1106.3), or the
/// diagnostics of a refresh that cannot be planned.
fn plan(
    project: &Project,
    read: &ReadProject,
    request: &PlanRequest,
    cycle: &Run<'_>,
    output: &mut Output<'_>,
) -> Result<Result<Plan, Vec<Diagnostic>>, CliError> {
    match plan_project(read, request, cycle.available()) {
        Ok(plan) => {
            run_report::keep_plan(output, &plan);
            if let Some(ops) = output.ops() {
                ops.keep_models(&plan, read);
            }
            Ok(Ok(plan))
        }
        Err(PlanError::Refresh(errors)) => Ok(Err(refresh_diagnostics(project, &errors))),
        Err(error) => Err(CliError::Internal(error.to_string())),
    }
}
