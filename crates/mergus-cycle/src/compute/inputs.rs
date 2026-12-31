//! The inputs of a run through `mergus-load`: the store opened, the sources the plan
//! reads attached through their care (MG-REQ-0426), and the extractions stage 5 runs before
//! any segment (MG-REQ-0704); and the raw tokens a plan is made from (MG-REQ-0711).

use mergus_contracts::{Told, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_load::{InputPorts, RunInputs, TriggerCheck, written};
use mergus_plan::{Plan, StepFailure};
use mergus_project::{ReadProject, Source};
use mergus_source::{AttachedSource, InspectError, SourceCare};

use super::source::attach_source;
use super::{WorkContext, is_raw, raw_input};
use crate::{CycleError, CyclePorts, Stop};

/// The inputs of `plan`; nothing is extracted yet.
///
/// # Errors
///
/// Stops with why they cannot be prepared.
pub(crate) fn run_inputs<'a>(
    context: &WorkContext<'a>,
    project: &'a ReadProject,
    plan: &Plan,
) -> Result<RunInputs<'a>, Stop> {
    let input_ports = input_ports(context);
    let secrets = context.ports.catalog_secrets();
    let root = project.root.as_path();
    let mut attach = |source: &Source, care: &SourceCare| attached(context, root, source, care);
    let inputs = RunInputs::open(&input_ports, &secrets, project, plan, &mut attach);
    Ok(inputs?)
}

/// `source` of the project at `root`, attached read-only with `care`.
fn attached(
    context: &WorkContext<'_>,
    root: &Path,
    source: &Source,
    care: &SourceCare,
) -> Result<AttachedSource, StepFailure> {
    // What a load compares with raw spills into the run's scratch directory (MG-REQ-0460.1).
    let database = Some(context.database);
    match attach_source(&context.ports, database, (root, source, care)) {
        Ok(Some(attached)) => Ok(attached),
        Ok(None) => {
            let error = InspectError::Unreachable {
                source_name: source.name.clone(),
                detail: text!("cycle-extracts"),
            };
            Err(StepFailure {
                rule: None,
                name: source.name.clone(),
                code: Some(error.code()),
                message: error.text(),
            })
        }
        Err(diagnostic) => Err(StepFailure {
            rule: None,
            name: source.name.clone(),
            code: Some(diagnostic.code),
            message: diagnostic.message,
        }),
    }
}

/// The inputs of `plan` for a preview, which loads nothing: raw as the last loads left it
/// (MG-REQ-0680).
///
/// # Errors
///
/// Stops with why they cannot be read.
pub(crate) fn loaded_inputs<'a>(
    context: &WorkContext<'a>,
    project: &'a ReadProject,
    plan: &Plan,
) -> Result<RunInputs<'a>, Stop> {
    // A store that was never written has no table to describe.
    let warehouse = project.configuration.warehouse(&project.root);
    let has_raw = written(context.ports.files, &warehouse.catalog);
    let raw = has_raw.then(|| raw_input(context, project)).transpose()?;
    let input_ports = input_ports(context);
    let root = project.root.as_path();
    let mut attach = |source: &Source, care: &SourceCare| attached(context, root, source, care);
    let inputs = RunInputs::as_loaded(&input_ports, project, plan, raw.as_ref(), &mut attach);
    Ok(inputs?)
}

/// The ports the inputs of a run use.
fn input_ports<'a>(context: &WorkContext<'a>) -> InputPorts<'a> {
    let ports = &context.ports;
    InputPorts {
        database: context.database,
        files: ports.files,
        clock: ports.clock,
        random: ports.random,
        environment: ports.env,
    }
}

/// The versions of the tables that models read and that are not models, by name.
pub(crate) type Tokens = BTreeMap<String, Option<String>>;

/// The raw token of each raw table of `inputs`, tables the models of `read` read, and the hash
/// of each of its seeds (MG-REQ-0711.1): those of the last loads, before a run extracts, or of
/// its own loads after (MG-REQ-0711.2).
///
/// # Errors
///
/// Stops with the diagnostic of why the store cannot be read, and with
/// [`CycleError::NoDatabase`] without a DuckDB, unless nothing was ever loaded.
pub(crate) fn raw_tokens<'i>(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    inputs: impl IntoIterator<Item = &'i String>,
) -> Result<Tokens, Stop> {
    let inputs: BTreeSet<String> = inputs
        .into_iter()
        .filter(|input| is_raw(input))
        .cloned()
        .collect();
    if inputs.is_empty() {
        return Ok(Tokens::new());
    }
    let (root, seeds) = (read.root.as_path(), &read.seeds.seeds);
    let Some(database) = ports.database else {
        let place = (ports.files, root);
        return TriggerCheck::tokens_before_loads(place, &read.configuration, seeds, &inputs)
            .ok_or(CycleError::NoDatabase.into());
    };
    let secrets = ports.catalog_secrets();
    let check = TriggerCheck {
        database,
        files: ports.files,
        secrets: &secrets,
        root,
        configuration: &read.configuration,
    };
    Ok(check.raw_tokens(seeds, &inputs)?)
}
