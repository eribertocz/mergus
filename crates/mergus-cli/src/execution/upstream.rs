//! The models upstream of a selection that it leaves out (MG-REQ-0717): an unpublished one joins
//! the plan, which skips it when it has a current result; a published one is only read, from its
//! current result, and a run that finds none stops. The models that tests name count as those
//! read (MG-REQ-0803.4).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;
use arrow::ipc::reader::FileReader;
use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_cycle::plan_project;
use mergus_plan::{Plan, PlanError, PlanRequest};
use mergus_ports::FileSystem;
use mergus_project::ReadProject;
use mergus_publish::TestPlan;
use mergus_quality::named_models;

use super::stages::StageContext;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::models::{Project, ProjectModel};
use crate::planning::refresh_diagnostics;

/// The code of a published model left out of a selection that has no current result
/// (MG-REQ-0717.3).
const NO_CURRENT_RESULT: &str = "MG-0720";

/// The models a selection names, and the plan request with those they need too.
pub(crate) type Requested = (BTreeSet<String>, PlanRequest);

/// A result file by the name of its model.
pub(super) type Files = BTreeMap<String, PathBuf>;

/// The results of the models a plan reads and leaves out.
#[derive(Default)]
pub(super) struct Left {
    /// The file of each, by the name of its model.
    pub(super) files: Files,
    /// The fingerprint of each one kept in work, by its model; the others were read from `prod`.
    pub(super) kept: BTreeMap<String, String>,
}

/// The other models that the tests of each model of `project` name.
fn named(project: &Project) -> BTreeMap<&str, BTreeSet<String>> {
    let names = project.models.iter().map(|model| model.name().to_owned());
    let names: BTreeSet<String> = names.collect();
    let models = project.models.iter();
    models
        .map(|model| (model.name(), named_models(&model.options, &names)))
        .collect()
}

/// The models of `project` in `asked`, and the unpublished ones they need, up to the first
/// published model: those upstream of them and those their tests name.
pub(crate) fn with_unpublished(project: &Project, asked: &BTreeSet<String>) -> BTreeSet<String> {
    let mut joined = asked.clone();
    let mut pending: Vec<String> = asked.iter().cloned().collect();
    let named = named(project);
    while let Some(name) = pending.pop() {
        let inputs = project.model(&name).map(|model| model.inputs.as_slice());
        let named = named.get(name.as_str()).into_iter().flatten();
        for input in inputs.unwrap_or_default().iter().chain(named) {
            let unpublished = |model: &ProjectModel| !model.published;
            if project.model(input).is_some_and(unpublished) && joined.insert(input.clone()) {
                pending.push(input.clone());
            }
        }
    }
    joined
}

/// The first model of `asked` that needs `name`, which it or its tests read, directly or
/// through steps of `plan`.
fn needing<'a>(
    project: &'a Project,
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
        let readers = near
            .iter()
            .flat_map(|name| project.readers(name).into_iter().chain(testers(name)));
        let readers: BTreeSet<&str> = readers.filter(|name| planned.contains(name)).collect();
        if let Some(found) = readers.iter().find(|name| asked.contains(**name)) {
            return Some(found);
        }
        near = readers
            .into_iter()
            .filter(|name| seen.insert(*name))
            .collect();
    }
    None
}

/// The names of the models of `plan`.
fn steps(plan: &Plan) -> impl Iterator<Item = &str> {
    plan.document().steps.iter().map(|step| step.model.as_str())
}

/// One line per model `plan` computes that `asked` leaves out, with the model of `asked` that
/// needs it (MG-REQ-0717.2).
pub(crate) fn joined(project: &Project, asked: &BTreeSet<String>, plan: &Plan) -> String {
    let mut text = String::new();
    for step in &plan.document().steps {
        if step.action == StepAction::Skip || asked.contains(&step.model) {
            continue;
        }
        if let Some(reader) = needing(project, plan, asked, &step.model) {
            // Writing to a `String` cannot fail.
            let _ = writeln!(
                text,
                "`{}` is computed too: `{reader}` needs it and it has no current result",
                step.model
            );
        }
    }
    text
}

/// The models of `project` that the steps of `plan` read, or that the tests of those `tested`
/// accepts name, and that are not in it: published ones.
pub(crate) fn left_out(
    project: &Project,
    plan: &Plan,
    tested: &dyn Fn(&Step) -> bool,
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
        .filter(|input| project.model(input).is_some() && !planned.contains(input.as_str()))
        .cloned()
        .collect()
}

/// The diagnostic of each model of `left` that has no current result: `wide`, a plan with them
/// too, computes it. It names the selector of `asked` that includes it (MG-REQ-0717.3).
pub(crate) fn stale(
    project: &Project,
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
            let message = format!(
                "model `{}` is published and not selected, and there is no result at hand with its \
                 current fingerprint; `{reader}` needs it: select it too, with `+{reader}`",
                step.model
            );
            Some(Diagnostic::of_code(NO_CURRENT_RESULT, message))
        })
        .collect()
}

/// The file of the current result of each published model that `plan`, made for `request`, reads,
/// itself or through the tests of `tests`, and leaves out: its candidate in work, one of the
/// results available to `request`, or its pinned table of `prod` when its definition is reused,
/// which `earlier` holds once it was read. Or the diagnostics of those that have none, or that
/// cannot be read.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a plan that cannot be made.
pub(super) fn results(
    (context, cycle, reuse): StageContext<'_, '_>,
    (project, read, asked): (&Project, &ReadProject, &BTreeSet<String>),
    (request, plan, tests): (&PlanRequest, &Plan, &TestPlan),
    earlier: &Left,
) -> Result<Result<Left, Vec<Diagnostic>>, CliError> {
    let left = left_out(project, plan, &|step| tests.tests(plan, step));
    if left.is_empty() {
        return Ok(Ok(Left::default()));
    }
    let mut request = request.clone();
    request.selected.extend(left.iter().cloned());
    let wide = match plan_project(read, &request, &BTreeSet::new()) {
        Ok(wide) => wide,
        Err(PlanError::Refresh(errors)) => return Ok(Err(refresh_diagnostics(project, &errors))),
        Err(error) => return Err(CliError::Internal(error.to_string())),
    };
    let stale = stale(project, asked, (plan, &wide), &left);
    if !stale.is_empty() {
        return Ok(Err(stale));
    }
    let (mut found, mut pinned) = (Left::default(), BTreeSet::new());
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
            pinned.insert(model);
        }
    }
    if let (Some(reuse), false) = (reuse, pinned.is_empty()) {
        // Read whatever their readers do: a reader skipped now is described with their columns,
        // and may be computed once the sources are extracted.
        request.available.clear();
        request.reuse.retain(|model, _| pinned.contains(model));
        let reading = plan_project(read, &request, &BTreeSet::new())
            .map_err(|error| CliError::Internal(error.to_string()))?;
        match reuse.pinned(context, (&reading, &pinned), cycle.scratch()) {
            Ok(read) => found.files.extend(read),
            Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
        }
    }
    Ok(Ok(found))
}

/// The schema of each result file of `results`, by model.
///
/// # Errors
///
/// Fails when one cannot be read.
pub(super) fn schemas(
    files: &dyn FileSystem,
    results: &Left,
) -> Result<BTreeMap<String, SchemaRef>, CliError> {
    let schema = |(model, path): (&String, &PathBuf)| {
        let unreadable =
            |error: String| CliError::Unreadable(format!("the result of model `{model}`: {error}"));
        let file = files
            .open(path)
            .map_err(|error| unreadable(error.to_string()))?;
        let rows =
            FileReader::try_new(file, None).map_err(|error| unreadable(error.to_string()))?;
        Ok((model.clone(), rows.schema()))
    };
    results.files.iter().map(schema).collect()
}
