//! The models upstream of a selection that it leaves out (MG-REQ-0717): an unpublished one joins
//! the plan, which skips it when it has a current result; a published one is only read, from its
//! current result, and a run that finds none stops.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;
use arrow::ipc::reader::FileReader;
use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_contracts::{Diagnostic, Text, text};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::FileSystem;
use mergus_project::{Model, ReadProject};
use mergus_publish::TestPlan;

use super::plan;
use crate::reuse::Reuse;
use crate::stages::Stage;
use crate::{CycleError, Stop, StoredResults, find_model, readers};

/// The code of a published model left out of a selection that has no current result
/// (MG-REQ-0717.3).
const NO_CURRENT_RESULT: &str = "MG-0720";

/// A result file by the name of its model.
pub(crate) type Files = BTreeMap<String, PathBuf>;

/// The results of the models a plan reads and leaves out.
#[derive(Default)]
pub(crate) struct Left {
    /// The file of each, by the name of its model.
    pub(crate) files: Files,
    /// The fingerprint of each one kept in work, by its model; the others were read from `prod`.
    pub(crate) kept: BTreeMap<String, String>,
}

/// The other tables that the tests of each model of `project` name.
fn named(project: &ReadProject) -> BTreeMap<&str, BTreeSet<String>> {
    let models = project.models.iter().map(|model| &model.declaration);
    models
        .map(|it| (it.name.as_str(), it.referenced()))
        .collect()
}

/// The models of `project` in `asked`, and the unpublished ones they need, up to the first
/// published model: those upstream of them and those their tests name.
pub(super) fn with_unpublished(
    project: &ReadProject,
    asked: &BTreeSet<String>,
) -> BTreeSet<String> {
    let layout = project.layout.models.iter();
    let published = layout.filter(|model| Model::is_published(&model.name));
    let published: BTreeSet<&str> = published.map(|model| model.name.as_str()).collect();
    let mut joined = asked.clone();
    let mut pending: Vec<String> = asked.iter().cloned().collect();
    let named = named(project);
    while let Some(name) = pending.pop() {
        let inputs = find_model(project, &name).map(|model| model.inputs.as_slice());
        let named = named.get(name.as_str()).into_iter().flatten();
        for input in inputs.unwrap_or_default().iter().chain(named) {
            let unpublished =
                find_model(project, input).is_some() && !published.contains(input.as_str());
            if unpublished && joined.insert(input.clone()) {
                pending.push(input.clone());
            }
        }
    }
    joined
}

/// The first model of `asked` that needs `name`, which it or its tests read, directly or
/// through steps of `plan`.
fn needing<'a>(
    project: &'a ReadProject,
    plan: &Plan,
    asked: &BTreeSet<String>,
    name: &'a str,
) -> Option<&'a str> {
    let planned: BTreeSet<&str> = steps(plan).collect();
    let named = named(project);
    let testers = |name: &str| {
        let testers = named.iter().filter(|(_, models)| models.contains(name));
        testers.map(|(model, _)| *model).collect::<Vec<_>>()
    };
    let (mut seen, mut near) = (BTreeSet::new(), BTreeSet::from([name]));
    while !near.is_empty() {
        let next = near
            .iter()
            .flat_map(|name| readers(project, name).into_iter().chain(testers(name)));
        let next: BTreeSet<&str> = next.filter(|name| planned.contains(name)).collect();
        if let Some(found) = next.iter().find(|name| asked.contains(**name)) {
            return Some(found);
        }
        near = next.into_iter().filter(|name| seen.insert(*name)).collect();
    }
    None
}

/// The names of the models of `plan`.
fn steps(plan: &Plan) -> impl Iterator<Item = &str> {
    plan.document().steps.iter().map(|step| step.model.as_str())
}

/// One line per model `plan` computes that `asked` leaves out, with the model of `asked` that
/// needs it (MG-REQ-0717.2).
pub(crate) fn joined(project: &ReadProject, asked: &BTreeSet<String>, plan: &Plan) -> Vec<Text> {
    let mut lines = Vec::new();
    for step in &plan.document().steps {
        if step.action == StepAction::Skip || asked.contains(&step.model) {
            continue;
        }
        if let Some(reader) = needing(project, plan, asked, &step.model) {
            lines.push(text!("cycle-computed-too", model = &step.model, reader));
        }
    }
    lines
}

/// The models of `project` that the steps of `plan` read, or that the tests of those `tested`
/// accepts name, and that are not in it: published ones.
pub(super) fn left_out(
    project: &ReadProject,
    plan: &Plan,
    tested: impl Fn(&Step) -> bool,
) -> BTreeSet<String> {
    let planned: BTreeSet<&str> = steps(plan).collect();
    let named = named(project);
    let none = BTreeSet::new();
    plan.document()
        .steps
        .iter()
        .flat_map(|step| {
            let tests = tested(step).then(|| named.get(step.model.as_str()));
            step.inputs.iter().chain(tests.flatten().unwrap_or(&none))
        })
        .filter(|input| find_model(project, input).is_some() && !planned.contains(input.as_str()))
        .cloned()
        .collect()
}

/// The diagnostic of each model of `left` that has no current result: `wide`, a plan with them
/// too, computes it. It names the selector of `asked` that includes it (MG-REQ-0717.3).
pub(super) fn stale(
    project: &ReadProject,
    asked: &BTreeSet<String>,
    (plan, wide): (&Plan, &Plan),
    left: &BTreeSet<String>,
) -> Vec<Diagnostic> {
    let computed = wide
        .document()
        .steps
        .iter()
        .filter(|step| step.action == StepAction::Compute && left.contains(&step.model));
    computed
        .filter_map(|step| {
            let reader = needing(project, plan, asked, &step.model)?;
            let message = text!("cycle-not-selected", model = &step.model, reader);
            Some(Diagnostic::of_code(NO_CURRENT_RESULT, message))
        })
        .collect()
}

/// The file of the current result of each published model that `planned`, made for `request`,
/// reads, itself or through the tests of `tests`, and leaves out: its candidate in work, one of
/// the results available to `request`, its table of `store` (MG-REQ-0531.2), or its pinned table of
/// `prod` when its definition is reused; `earlier` holds what was read of the last two.
///
/// # Errors
///
/// Stops with the diagnostics of those that have none, or that cannot be read, and with
/// [`CycleError::Internal`] for a plan that cannot be made.
pub(crate) fn results(
    (stage, store): (&Stage<'_, '_>, &StoredResults<'_>),
    (request, planned, tests): (&PlanRequest, &Plan, &TestPlan),
    earlier: &Left,
) -> Result<Left, Stop> {
    let (read, cycle) = (stage.read, stage.cycle);
    let left = left_out(read, planned, |step| tests.tests(planned, step));
    if left.is_empty() {
        return Ok(Left::default());
    }
    let mut request = request.clone();
    request.selected.extend(left.iter().cloned());
    let wide = plan(read, &request)?;
    let stale = stale(read, stage.asked, (planned, &wide), &left);
    if !stale.is_empty() {
        return Err(stale.into());
    }
    let (mut found, mut elsewhere) = (Left::default(), BTreeSet::new());
    let steps = wide.document().steps.iter();
    for step in steps.filter(|step| left.contains(&step.model)) {
        let model = step.model.clone();
        if request.available.contains(&step.fingerprint) {
            found
                .files
                .insert(model.clone(), cycle.result(&step.fingerprint));
            found.kept.insert(model, step.fingerprint.clone());
        } else if let (Some(file), None) = (earlier.files.get(&model), earlier.kept.get(&model)) {
            found.files.insert(model, file.clone());
        } else {
            elsewhere.insert(model);
        }
    }
    let scratch = cycle.scratch();
    let stored = store.stored_files(&wide, &request.stored, &elsewhere, scratch)?;
    let pinned: BTreeSet<String> = elsewhere
        .into_iter()
        .filter(|model| !stored.contains_key(model))
        .collect();
    found.files.extend(stored);
    if let (Some(reuse), false) = (stage.reuse, pinned.is_empty()) {
        let read = pinned_results(stage, reuse, request, &pinned)?;
        found.files.extend(read);
    }
    Ok(found)
}

/// The pinned tables of `prod` of the models `wanted`, which steps of `request` read.
fn pinned_results(
    stage: &Stage<'_, '_>,
    reuse: &Reuse<'_>,
    mut request: PlanRequest,
    wanted: &BTreeSet<String>,
) -> Result<Files, Stop> {
    // Read whatever their readers do: a reader skipped now is described with their columns, and
    // may be computed once the sources are extracted.
    request.available.clear();
    request.reuse.retain(|model, _| wanted.contains(model));
    let reading = plan(stage.read, &request)?;
    reuse.pinned(stage.context, (&reading, wanted), stage.cycle.scratch())
}

/// The schema of each result file of `results`, by model.
///
/// # Errors
///
/// Fails when one cannot be read.
pub(crate) fn schemas(
    files: &dyn FileSystem,
    results: &Left,
) -> Result<BTreeMap<String, SchemaRef>, CycleError> {
    let schema = |(model, path): (&String, &PathBuf)| {
        let unreadable =
            |error: Text| CycleError::Unreadable(text!("cycle-result-of", model, error));
        let file = files.open(path).map_err(|error| unreadable(error.text()))?;
        let rows = FileReader::try_new(file, None)
            .map_err(|error| unreadable(Text::verbatim(error.to_string())))?;
        Ok((model.clone(), rows.schema()))
    };
    results.files.iter().map(schema).collect()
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
