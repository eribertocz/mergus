//! The results a run that starts now would find, which make a plan and the selector `changed`
//! those of that run (MG-REQ-0712, MG-REQ-1305), and what it would miss (MG-REQ-0717.3).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, PlanError, PlanRequest};
use mergus_project::Configuration;
use mergus_runtime::{Found, Run, publishes};

use super::reuse::reused;
use super::upstream::{left_out, stale};
use super::{of_run, stored};
use crate::diagnostic::Diagnostic;
use crate::environment::of_environment;
use crate::error::CliError;
use crate::inputs::last_tokens;
use crate::models::Project;
use crate::planning::refresh_diagnostics;
use crate::run::Ports;
use crate::selection::{Selected, asks_changed, select};
use crate::time::run_start;

/// The warning of each published model that `plan`, made for `request`, reads and leaves out and
/// that has no current result: the run of this plan stops there (MG-REQ-0717.3). Or the
/// diagnostics of a refresh that cannot be planned.
pub(crate) fn missed(
    project: &Project,
    asked: &BTreeSet<String>,
    plan: &Plan,
    mut request: PlanRequest,
) -> Result<Result<Vec<Diagnostic>, Vec<Diagnostic>>, CliError> {
    let left = left_out(project, plan, &|step| step.action == StepAction::Compute);
    if left.is_empty() {
        return Ok(Ok(Vec::new()));
    }
    request.selected.extend(left.iter().cloned());
    let wide = match planned_models(project, &request)? {
        Ok(wide) => wide,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let mut stale = stale(project, asked, (plan, &wide), &left);
    for diagnostic in &mut stale {
        diagnostic.warning = true;
    }
    Ok(Ok(stale))
}

/// The plan of the run of `project`, with the `configuration` of every environment, that starts
/// now, given in `request` and `found` what [`with_results`] gave: a result whose blocking tests
/// did not pass yet is in it only when that run tests it (MG-REQ-0803.3). Or the diagnostics of a
/// refresh that cannot be planned.
pub(crate) fn planned_run(
    ports: &Ports<'_>,
    (project, configuration): (&Project, &Configuration),
    (request, found): (&PlanRequest, &Found),
) -> Result<Result<Plan, Vec<Diagnostic>>, CliError> {
    let made = found.plan(
        |plan| publishes(configuration, ports.env, plan),
        |available| {
            let mut request = request.clone();
            request.available.clone_from(available);
            planned_models(project, &request).map_err(Err)?.map_err(Ok)
        },
    );
    match made {
        Ok(plan) => Ok(Ok(plan)),
        Err(Ok(diagnostics)) => Ok(Err(diagnostics)),
        Err(Err(error)) => Err(error),
    }
}

/// The plan of `request` for `project`, or the diagnostics of a refresh that cannot be planned.
fn planned_models(
    project: &Project,
    request: &PlanRequest,
) -> Result<Result<Plan, Vec<Diagnostic>>, CliError> {
    match mergus_plan::plan(&project.planned_models(), request) {
        Ok(plan) => Ok(Ok(plan)),
        Err(PlanError::Refresh(errors)) => Ok(Err(refresh_diagnostics(project, &errors))),
        Err(error) => Err(CliError::Internal(error.to_string())),
    }
}

/// Gives `request` what a run of `project` that starts now would plan with: the results in work,
/// in the raw store and in `prod` (MG-REQ-0712), the raw tokens of the last loads, since nothing
/// is extracted (MG-REQ-0711.2), and the macros and parameters the models use. Returns
/// the results in work, those whose tests did not pass yet too, or the diagnostics of why one
/// cannot be read.
pub(crate) fn with_results(
    ports: &Ports<'_>,
    project: &Project,
    configuration: &Configuration,
    request: &mut PlanRequest,
) -> Result<Result<Found, Vec<Diagnostic>>, CliError> {
    match reused(ports, project, configuration)? {
        Ok(reuse) => request.reuse = reuse,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    }
    match last_tokens(ports, project, configuration)? {
        Ok(tokens) => request.versions = tokens,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    }
    match stored::tables(ports, project, configuration)? {
        Ok(stored) => request.stored = stored,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    }
    let found = match Run::results(ports.files, &project.root) {
        Ok(found) => found,
        Err(error) => return Ok(Err(vec![of_run(&error)?])),
    };
    request.available.clone_from(&found.proved);
    project.add_uses(request, &of_environment(ports, configuration)?);
    Ok(Ok(found))
}

/// What `words` select of `project`, without what `exclude` selects (MG-REQ-1305), with
/// `changed` the models a run that starts now would compute: those without a result of their
/// current fingerprint. Or the diagnostics of why these are not known.
///
/// # Errors
///
/// Fails when the selection is invalid, or the results cannot be read.
pub(crate) fn selected(
    ports: &Ports<'_>,
    project: &Project,
    configuration: &Configuration,
    (words, exclude): (&[&str], Option<&str>),
) -> Result<Result<Selected, Vec<Diagnostic>>, CliError> {
    let mut changed = BTreeSet::new();
    if asks_changed(words, exclude) {
        let every = project.models.iter().map(|model| model.name().to_owned());
        let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, every.collect());
        request.run_start = Some(run_start(ports.clock)?);
        let found = match with_results(ports, project, configuration, &mut request)? {
            Ok(found) => found,
            Err(diagnostics) => return Ok(Err(diagnostics)),
        };
        let plan = match planned_run(ports, (project, configuration), (&request, &found))? {
            Ok(plan) => plan,
            Err(diagnostics) => return Ok(Err(diagnostics)),
        };
        let steps = plan.document().steps.iter();
        let computed = steps.filter(|step| step.action == StepAction::Compute);
        changed = computed.map(|step| step.model.clone()).collect();
    }
    select(project, words, exclude, &changed).map(Ok)
}
