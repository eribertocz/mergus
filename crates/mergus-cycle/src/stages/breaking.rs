//! What would break who reads a table (MG-REQ-0668): a run stops before it computes until a person
//! accepts it, for that change of that table alone.

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Diagnostic, Text, text};
use mergus_plan::Plan;
use mergus_ports::FileSystem;
use mergus_project::{
    Breaking, Declaration, Fault, ProjectError, ReadProject, Rule, Shape, breaking_detail,
    metrics_of,
};
use mergus_publish::{PublishTarget, current_manifest};

use super::Stage;
use crate::stored_results::Made;
use crate::{CycleError, Stop, project_diagnostic, shares_prod_gold};

/// What a person accepted that a run changes: each table with what changes in it, in the order of
/// their names.
pub type Accepted = BTreeMap<String, Vec<Text>>;

/// The changes of the models of `plan` that break who reads the tables `made`, which were accepted.
///
/// # Errors
///
/// Stops with `T213` for each table that nobody accepted, before any model is computed.
pub(super) fn accepted(stage: &Stage<'_, '_>, plan: &Plan, made: &Made) -> Result<Accepted, Stop> {
    let (ports, read) = (&stage.context.ports, stage.read);
    let env = ports.env;
    // A pointer that cannot be read stops the publication, which says so.
    let current = current_manifest(ports.files, &read.root, stage.every, env).unwrap_or_default();
    let current = current.iter().flat_map(|manifest| &manifest.tables);
    let published: BTreeMap<&str, &str> = current
        .map(|table| (table.name.as_str(), table.physical.as_str()))
        .collect();
    // An environment in the store of `prod` gives no name.
    let names = !shares_prod_gold(stage.every, env);
    let model = model_text(ports.files, stage.target)?;
    let (mut accepted, mut refused) = (Accepted::new(), Vec::new());
    for step in &plan.document().steps {
        let name = step.model.as_str();
        let Some(declaration) = read.declaration(name) else {
            continue;
        };
        let was = match published.get(name) {
            Some(physical) => made.shape_of(physical),
            None => made.last_shape(name, env),
        };
        let mut details = Vec::new();
        if let Some(was) = was.and_then(Shape::parse) {
            let breaks = was.breaks(&declaration.shape());
            if !breaks.is_empty() {
                let readers = readers(read, &model, name, &breaks);
                details.push(breaking_detail(name, &breaks, &readers));
            }
        }
        if names && made.is_of_person(name) {
            details.push(text!("project-breaks-not-own", name));
        }
        if details.is_empty() {
            continue;
        }
        if stage.accepted.contains(name) {
            accepted.insert(name.to_owned(), details);
            continue;
        }
        let details = details.into_iter();
        refused.extend(details.map(|detail| refusal(declaration, detail)));
    }
    if refused.is_empty() {
        return Ok(accepted);
    }
    Err(refused.into())
}

/// `T213`: the change of `declaration` that `detail` says waits for a person.
fn refusal(declaration: &Declaration, detail: Text) -> Diagnostic {
    let fault = Fault {
        rule: Rule::T213,
        path: declaration.path.clone(),
        line: Some(declaration.line_of(&["name"])),
        column: None,
        detail,
    };
    Diagnostic {
        hint: Some(text!("cycle-hint-accept", name = &declaration.name)),
        ..project_diagnostic(&ProjectError::Pauta(fault))
    }
}

/// The models and the metrics that read what `breaks` in the table `name`.
fn readers(read: &ReadProject, model: &str, name: &str, breaks: &[Breaking]) -> Vec<String> {
    let models = read.readers_of(name, breaks).into_iter();
    let models = models.map(str::to_owned);
    models.chain(metrics_of(model, name, breaks)).collect()
}

/// The text of the semantic model that the run publishes with; empty without one.
fn model_text(files: &dyn FileSystem, target: Option<&PublishTarget>) -> Result<String, Stop> {
    let Some(model) = target.and_then(|target| target.model.as_ref()) else {
        return Ok(String::new());
    };
    let bytes = files.read(model).map_err(CycleError::Port)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The names of the tables of `accepted`.
pub(super) fn tables(accepted: &Accepted) -> BTreeSet<String> {
    accepted.keys().cloned().collect()
}
