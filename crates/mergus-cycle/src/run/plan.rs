//! Stages 2 and 3: the read project resolved, ordered and fingerprinted into a plan by
//! `mergus-plan`, with the complete candidates as available results (MG-REQ-0707.1).

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::{Plan, PlanError, PlanModel, PlanRequest, parameter_entry};
use mergus_project::{Parameters, RUN_PARAMETERS, RunParameter};
use serde_json::Value;

use super::ReadProject;

/// The models of `project` as `mergus-plan` plans them.
#[must_use]
pub fn plan_models(project: &ReadProject) -> Vec<PlanModel> {
    project
        .models
        .iter()
        .map(|model| {
            PlanModel::from_project(
                &model.options,
                &model.identifier,
                &model.definition_code,
                &with_macros(&model.inputs, &model.macros),
            )
            .with_tests(&model.tests)
        })
        .collect()
}

/// The inputs a plan gives a model: the tables `inputs` it reads and the `macros` it uses,
/// `macro:<name>` to its hash (MG-REQ-0644.2).
#[must_use]
pub fn with_macros(inputs: &[String], macros: &BTreeMap<String, String>) -> Vec<String> {
    inputs.iter().chain(macros.keys()).cloned().collect()
}

/// Gives `request` what the fingerprint of the model `name` takes besides its tables: the
/// hashes of its `macros` (MG-REQ-0644.2), the type and value of each of `parameters` it
/// `reads` (MG-REQ-0696), and those of `$run_time` and `$run_date` when it reads them, from the
/// start of the run (MG-REQ-0711). The period of an incremental model computed whole is every
/// instant (MG-REQ-0652.6), the same in every run, so it enters no fingerprint.
pub fn add_uses(
    request: &mut PlanRequest,
    name: &str,
    macros: &BTreeMap<String, String>,
    (reads, parameters): (&[String], &Parameters),
) {
    let hashes = macros
        .iter()
        .map(|(name, hash)| (name.clone(), Some(hash.clone())));
    request.versions.extend(hashes);
    let entry = |name: &String| {
        let found = parameters.get(name)?;
        let entry = parameter_entry(&found.data_type.to_string(), &found.json);
        Some((name.clone(), entry))
    };
    let read: BTreeMap<_, _> = reads.iter().filter_map(entry).collect();
    if !read.is_empty() {
        request.parameters.insert(name.to_owned(), read);
    }
    let of_run = |parameter: &&RunParameter| reads.iter().any(|name| name == parameter.name);
    let values = |parameter: &RunParameter| {
        let value = match parameter.name {
            "run_date" => request.run_date().into(),
            "run_time" => request.run_time().into(),
            _ => return None,
        };
        let entry = parameter_entry(&parameter.data_type.to_string(), &value);
        Some((parameter.name.to_owned(), entry))
    };
    let run = RUN_PARAMETERS.iter().filter(of_run).filter_map(values);
    let run: BTreeMap<String, Value> = run.collect();
    if !run.is_empty() {
        request.run_parameters.insert(name.to_owned(), run);
    }
}

/// Plans `project` for `request`, with `available`, the fingerprints of the complete
/// candidates, added to its available results, so that a step whose result is a candidate
/// is `skip` with reason `result_available` (MG-REQ-0707.1). Reads no data (MG-REQ-0701).
///
/// # Errors
///
/// Fails with the [`PlanError`] of `mergus-plan`.
pub fn plan_project(
    project: &ReadProject,
    request: &PlanRequest,
    available: &BTreeSet<String>,
) -> Result<Plan, PlanError> {
    let mut request = request.clone();
    request.available.extend(available.iter().cloned());
    let parameters = &project.configuration.parameters;
    for model in &project.models {
        let reads = (model.parameters.as_slice(), parameters);
        add_uses(&mut request, &model.options.name, &model.macros, reads);
    }
    mergus_plan::plan(&plan_models(project), &request)
}
