//! Stages 2 to 4: from what a command asks of a project to its plan and what the gates find in
//! it. A plan, the check after a save, a preview and a run all plan here, so that a plan says
//! what the run that starts now does (MG-REQ-0712, MG-REQ-1305).

mod basis;
mod gates;
mod upstream;

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::VersionRef;
use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_contracts::{Diagnostic, Location, Text, Told, text};
use mergus_load::RawRead;
use mergus_plan::{
    Gate, GateReport, GateResult, Instant, Plan, PlanError, PlanRequest, RefreshError,
};
use mergus_ports::Clock;
use mergus_project::{ProjectError, ReadModel, ReadProject};

pub(crate) use basis::Basis;
pub(crate) use gates::{blocked, gates};
pub(crate) use upstream::{Files, Left, joined, results, schemas};

use crate::compute::{Tokens, is_raw, raw_read, stored};
use crate::reuse::{Reuse, reused};
use crate::selection::{Selected, asks_changed, raw_reached, select};
use crate::{
    CycleError, CyclePorts, Found, ProjectView, Run, Stop, find_model, plan_project,
    project_diagnostic, publishes,
};
use upstream::{left_out, stale, with_unpublished};

/// What a command asks to compute: the models it names, and the plan request with the
/// unpublished ones they need too (MG-REQ-0717.2).
#[derive(Clone, Debug)]
pub struct Asked {
    /// The models the command names.
    pub models: BTreeSet<String>,
    /// Its plan request, for a run that starts now.
    pub request: PlanRequest,
    /// The lowercase names of the raw tables that the selection reaches; `None` for all of them.
    pub raw: Option<BTreeSet<String>>,
}

impl Asked {
    /// What the words `words` ask of `view`, without what `exclude` selects (MG-REQ-1305), by a
    /// run that starts now, whose instant is read once (MG-REQ-0655.1).
    ///
    /// # Errors
    ///
    /// Fails when the selection is invalid, or the changed models are not known.
    pub fn of(
        ports: &CyclePorts<'_>,
        view: &ProjectView,
        words: &[&str],
        exclude: Option<&str>,
    ) -> Result<Self, Stop> {
        let changed = changed(ports, view, words, exclude)?;
        let selected = select(&view.read, words, exclude, &changed)?;
        let raw = raw_reached(&view.read, (words, exclude), &changed, &selected)?;
        let models: BTreeSet<String> = selected.into_keys().collect();
        let names = with_unpublished(&view.read, &models);
        let request = request(ports, names)?;
        Ok(Self {
            models,
            request,
            raw,
        })
    }
}

/// The plan request of `models`, for a run that starts now.
pub(crate) fn request(
    ports: &CyclePorts<'_>,
    models: BTreeSet<String>,
) -> Result<PlanRequest, CycleError> {
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, models);
    request.run_start = Some(run_start(ports.clock)?);
    Ok(request)
}

/// The instant a run or a plan starts, read once from `clock` (MG-REQ-0655.1): the plan
/// reads no clock (MG-REQ-0004).
fn run_start(clock: &dyn Clock) -> Result<Instant, CycleError> {
    let seconds = clock.now().unix_nanos().div_euclid(1_000_000_000);
    i64::try_from(seconds)
        .ok()
        .and_then(Instant::from_unix_seconds)
        .ok_or_else(|| CycleError::Internal(text!("cycle-clock")))
}

/// What `words` select of `view`, without what `exclude` selects (MG-REQ-1305), with `changed`
/// the models a run that starts now would compute: those without a result of their current
/// fingerprint.
///
/// # Errors
///
/// Fails when the selection is invalid, or the results cannot be read.
pub fn selected(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    words: &[&str],
    exclude: Option<&str>,
) -> Result<Selected, Stop> {
    let changed = changed(ports, view, words, exclude)?;
    Ok(select(&view.read, words, exclude, &changed)?)
}

/// The models that a run of `view` that starts now would compute, when `words` or `exclude` ask
/// for them.
fn changed(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    words: &[&str],
    exclude: Option<&str>,
) -> Result<BTreeSet<String>, Stop> {
    let mut changed = BTreeSet::new();
    if asks_changed(words, exclude) {
        let models = view.read.models.iter();
        let every = models.map(|model| model.options.name.clone());
        let basis = basis(ports, view, request(ports, every.collect())?)?;
        let plan = basis.plan(&view.read, publishing(ports, view))?;
        let steps = plan.document().steps.iter();
        let computed = steps.filter(|step| step.action == StepAction::Compute);
        changed = computed.map(|step| step.model.clone()).collect();
    }
    Ok(changed)
}

/// Whether the run of `view` that a plan is for publishes.
fn publishing(ports: &CyclePorts<'_>, view: &ProjectView) -> impl Fn(&Plan) -> bool {
    |plan| publishes(&view.every, ports.env, plan)
}

/// `request` with what a run of `view` that starts now would plan with: the results in work, in
/// the store and in `prod` (MG-REQ-0712), and the raw tokens of the last complete raw, since nothing
/// is loaded (MG-REQ-0757.2).
fn basis(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    mut request: PlanRequest,
) -> Result<Basis, Stop> {
    if let Some(reuse) = reused(ports, view)? {
        reuse.give(&mut request);
    }
    request.versions = last_raw(ports, &view.read, None)?.tokens;
    if let Some(database) = ports.database {
        request.stored = stored::of_project(ports, database, &view.read)?.stored()?;
    }
    Ok(Basis::new(
        request,
        Run::results(ports.files, &ports.work(&view.read.root, &view.every)?)?,
    ))
}

/// Raw as a run that starts now reads it, or as the version `at` of the store holds it, with the
/// version of each table and seed the models of `read` read, selected or not (MG-REQ-0711.1).
pub(crate) fn last_raw(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    at: Option<&VersionRef>,
) -> Result<RawRead, Stop> {
    raw_read(ports, read, inputs(read), at)
}

/// No version of any raw table of `read`, for a plan that executes nothing: that of a run that
/// stops at stage 4 because they cannot be read, or one made only to know the types of raw.
pub(crate) fn unknown_tokens(read: &ReadProject) -> Tokens {
    inputs(read)
        .filter(|input| is_raw(input))
        .map(|input| (input.clone(), None))
        .collect()
}

/// Gives `request` the tokens of the [`last_raw`] of `read`, which it returns, or none and why
/// they cannot be read, which a run says only once the gates passed: a gate can name the cause.
///
/// # Errors
///
/// Fails when no DuckDB is available, or for a defect of Mergus.
pub(crate) fn give_raw(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    request: &mut PlanRequest,
) -> Result<(RawRead, Option<Stop>), Stop> {
    match last_raw(ports, read, None) {
        Ok(raw) => {
            request.versions = raw.tokens.clone();
            Ok((raw, None))
        }
        Err(refused @ Stop::Refused(_)) => {
            request.versions = unknown_tokens(read);
            Ok((RawRead::default(), Some(refused)))
        }
        Err(stop) => Err(stop),
    }
}

/// The tables the models of `read` read, a table once per model that reads it.
fn inputs(read: &ReadProject) -> impl Iterator<Item = &String> {
    read.models.iter().flat_map(|model| &model.inputs)
}

/// The plan of `request` for `read`.
///
/// # Errors
///
/// Stops with the diagnostics of a refresh that cannot be planned.
pub(crate) fn plan(read: &ReadProject, request: &PlanRequest) -> Result<Plan, Stop> {
    plan_project(read, request, &BTreeSet::new()).map_err(|error| unplanned(read, error))
}

/// Why the models of `read` cannot be planned: one coded diagnostic per refresh error, in their
/// order, located at the file of its model (MG-REQ-0654.1, MG-REQ-0657.2, MG-REQ-0661.1).
pub(crate) fn unplanned(read: &ReadProject, error: PlanError) -> Stop {
    let located = |error: &RefreshError| Diagnostic {
        location: find_model(read, error.model())
            .map(|model| Location::at(&model.options.path, None)),
        ..Diagnostic::of_code(error.code(), error.text())
    };
    match error {
        PlanError::Refresh(errors) => Stop::Refused(errors.iter().map(located).collect()),
        error => CycleError::Internal(error.text()).into(),
    }
}

/// Stages 3 and 4: the plan of `basis` for `read`, whose run publishes when `publishes` says so,
/// what `then` makes of it before the gates, and what the gates found.
///
/// # Errors
///
/// Stops with the diagnostics of a refresh that cannot be planned, with what a model asks for and
/// Mergus does not run yet, with what `then` stops with,
/// and with the errors of the `pii` options (MG-REQ-1035.5).
pub(crate) fn plan_and_gates<T>(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    (basis, publishes): (&Basis, impl Fn(&Plan) -> bool),
    then: impl FnOnce(&Plan) -> Result<T, Stop>,
) -> Result<(Plan, T, GateReport), Stop> {
    let plan = basis.plan(read, publishes)?;
    none_unsupported(read, &plan)?;
    let made = then(&plan)?;
    let gates = gates(ports.sql_parser, read)?;
    Ok((plan, made, gates))
}

/// The plan of a run that starts now, which executes nothing.
#[derive(Clone, Debug)]
pub struct PlannedRun {
    /// The plan.
    pub plan: Plan,
    /// One line per model it computes that the command does not name (MG-REQ-0717.2).
    pub joined: Vec<Text>,
    /// The models whose sources a run extracts first, so that it may compute them though the
    /// plan skips them (MG-REQ-0711.2).
    pub extracted_first: Vec<String>,
    /// A warning per published model it reads that has no current result: a run of it stops there
    /// (MG-REQ-0717.3).
    pub missed: Vec<Diagnostic>,
}

/// Plans `asked` of `view` as a run that starts now does.
///
/// # Errors
///
/// Stops with why the results cannot be read, a refresh that cannot be planned, a column of
/// personal data that reaches gold (MG-REQ-1036.1), or what a model asks for and Mergus does not
/// run yet: the run of this plan would be refused in
/// stage 4, before anything is extracted.
pub fn plan_run(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    asked: Asked,
) -> Result<PlannedRun, Stop> {
    let Asked {
        models,
        request,
        raw,
    } = asked;
    let read = &view.read;
    let basis = basis(ports, view, request)?;
    let missed = |plan: &Plan| missed(read, &models, plan, &basis.request);
    let publishing = publishing(ports, view);
    let (plan, missed, gates) = plan_and_gates(ports, read, (&basis, publishing), missed)?;
    let refused = |(gate, result): &(Gate, GateResult)| match result {
        GateResult::Blocked(errors) if *gate == Gate::Pii => blocked(errors),
        _ => Vec::new(),
    };
    let refused: Vec<Diagnostic> = gates.results().iter().flat_map(refused).collect();
    if !refused.is_empty() {
        return Err(refused.into());
    }
    Ok(PlannedRun {
        joined: joined(read, &models, &plan),
        extracted_first: extracted_first(&plan, raw.as_ref()),
        missed,
        plan,
    })
}

/// The warning of each published model that `plan`, made for `request`, reads and leaves out and
/// that has no current result: the run of this plan stops there (MG-REQ-0717.3).
fn missed(
    read: &ReadProject,
    asked: &BTreeSet<String>,
    planned: &Plan,
    request: &PlanRequest,
) -> Result<Vec<Diagnostic>, Stop> {
    let computed = |step: &Step| step.action == StepAction::Compute;
    let left = left_out(read, planned, computed);
    if left.is_empty() {
        return Ok(Vec::new());
    }
    let mut request = request.clone();
    request.selected.extend(left.iter().cloned());
    let wide = plan(read, &request)?;
    let mut stale = stale(read, asked, (planned, &wide), &left);
    for diagnostic in &mut stale {
        diagnostic.warning = true;
    }
    Ok(stale)
}

/// The steps of `plan` that read, directly or through others, a table of `loaded`, the lowercase
/// names of those that the run loads, or any of raw without it (MG-REQ-0757.1).
fn extracted_first(plan: &Plan, loaded: Option<&BTreeSet<String>>) -> Vec<String> {
    let named = |input: &str| loaded.is_none_or(|tables| tables.contains(&input.to_lowercase()));
    let loads = |input: &str| is_raw(input) && named(input);
    let mut fed: BTreeSet<&str> = BTreeSet::new();
    let mut found = Vec::new();
    // Each step comes after the steps it reads.
    for step in &plan.document().steps {
        let reads = |input: &String| loads(input) || fed.contains(input.as_str());
        if step.inputs.iter().any(reads) {
            fed.insert(&step.model);
            found.push(step.model.clone());
        }
    }
    found
}

/// Stops with what the models that `plan` computes ask for and this Mergus does not run yet
/// (`T214`).
fn none_unsupported(read: &ReadProject, plan: &Plan) -> Result<(), Stop> {
    let steps = plan.document().steps.iter();
    let models = steps.filter_map(|step| find_model(read, &step.model));
    let faults = models.flat_map(|model| model.declaration.unsupported());
    let refused: Vec<Diagnostic> = faults
        .map(|fault| project_diagnostic(&ProjectError::Pauta(fault)))
        .collect();
    if refused.is_empty() {
        return Ok(());
    }
    Err(refused.into())
}

/// Stages 1 to 4 alone, executing and keeping nothing: what `mergus dev` runs after each save
/// (MG-REQ-1308). Checks the run of `request` for `view` and returns the name of each model by
/// its file. No lock is taken, no source read and nothing published.
///
/// # Errors
///
/// Stops with every diagnostic of the stage that stops the run.
pub fn check_run(
    ports: &CyclePorts<'_>,
    view: &ProjectView,
    mut request: PlanRequest,
) -> Result<BTreeMap<String, String>, Stop> {
    let read = &view.read;
    let reuse = reused(ports, view)?;
    if let Some(reuse) = &reuse {
        reuse.give(&mut request);
    }
    let (_, unread) = give_raw(ports, read, &mut request)?;
    let shared = |plan: &Plan| not_shared(reuse.as_ref(), ports.env, plan);
    let basis = Basis::new(request, Found::default());
    let publishing = publishing(ports, view);
    let (_, (), gates) = plan_and_gates(ports, read, (&basis, publishing), shared)?;
    gates.clear().map_err(|found| blocked(found.errors()))?;
    match unread {
        Some(stop) => Err(stop),
        None => {
            let named =
                |model: &ReadModel| (model.options.path.clone(), model.options.name.clone());
            Ok(read.models.iter().map(named).collect())
        }
    }
}

/// Stops with `MG-1202` when `plan`, of the environment `environment`, would write a table of the
/// `prod` manifest of `reuse` (MG-REQ-1202.2).
pub(crate) fn not_shared(
    reuse: Option<&Reuse<'_>>,
    environment: &str,
    plan: &Plan,
) -> Result<(), Stop> {
    reuse.map_or(Ok(()), |reuse| reuse.not_shared(environment, plan))
}
