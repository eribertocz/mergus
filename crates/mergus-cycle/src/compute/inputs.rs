//! The inputs of a run through `mergus-load`: its loads, each source attached through its care
//! (MG-REQ-0426), what its models read of raw, and the raw tokens a plan is made from
//! (MG-REQ-0711).

use mergus_contracts::{Told, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_adapter::VersionRef;
use mergus_load::{
    CompleteRaw, InputPorts, Loadable, RawLoads, RawRead, RunInputs, TableState, TriggerCheck,
    Wanted, written,
};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::Database;
use mergus_project::{ReadProject, Source};
use mergus_source::{AttachedSource, InspectError, SourceCare};

use super::source::attach_source;
use super::{WorkContext, is_raw, raw_input};
use crate::{CycleError, CyclePorts, Stop};

/// The loads of `wanted` of `project`, but of the sources `stopped`; nothing is loaded yet.
///
/// # Errors
///
/// Stops with why they cannot be prepared.
pub(crate) fn open_loads<'a>(
    context: &'a WorkContext<'_>,
    project: Loadable<'a>,
    chosen: (Wanted<'_>, BTreeMap<String, StepFailure>),
) -> Result<RawLoads<'a>, Stop> {
    let input_ports = input_ports(context);
    let secrets = context.ports.catalog_secrets();
    let root = project.root;
    let attach = move |source: &Source, care: &SourceCare| {
        attached_source((&context.ports, context.database), root, source, care)
    };
    let loads = RawLoads::open(&input_ports, &secrets, project, chosen, Box::new(attach));
    Ok(loads?)
}

/// `source` of the project at `root`, attached read-only with `care`.
///
/// # Errors
///
/// Fails when the source cannot be opened, or is one that is not attached.
pub fn attached_source(
    (ports, database): (&CyclePorts<'_>, &dyn Database),
    root: &Path,
    source: &Source,
    care: &SourceCare,
) -> Result<AttachedSource, StepFailure> {
    // What a load compares with raw spills into the run's scratch directory (MG-REQ-0460.1).
    match attach_source(ports, Some(database), (root, source, care)) {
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

/// The inputs of `plan`: raw as the version `at` of the store holds it, or as it is now
/// (MG-REQ-0754.4).
///
/// # Errors
///
/// Stops with why they cannot be read.
pub(crate) fn run_inputs<'a>(
    context: &WorkContext<'_>,
    project: &'a ReadProject,
    plan: &Plan,
    at: Option<&VersionRef>,
) -> Result<RunInputs<'a>, Stop> {
    // A store that was never written has no table to describe.
    let warehouse = project.configuration.warehouse(&project.root);
    let has_raw = written(context.ports.files, &warehouse.catalog);
    let mut raw = has_raw.then(|| raw_input(context, project)).transpose()?;
    if let Some(raw) = &mut raw {
        raw.snapshot = at.and_then(|version| version.as_str().parse().ok());
    }
    let input_ports = input_ports(context);
    let root = project.root.as_path();
    let mut attach = |source: &Source, care: &SourceCare| {
        attached_source((&context.ports, context.database), root, source, care)
    };
    let inputs = RunInputs::as_loaded(&input_ports, project, plan, raw.as_ref(), &mut attach);
    Ok(inputs?)
}

/// The ports the inputs of a run use.
fn input_ports<'c>(context: &'c WorkContext<'_>) -> InputPorts<'c> {
    let ports = &context.ports;
    InputPorts {
        database: context.database,
        files: ports.files,
        clock: ports.clock,
        random: ports.random,
        environment: ports.env,
        work: &context.work,
    }
}

/// The versions of the tables that models read and that are not models, by name.
pub(crate) type Tokens = BTreeMap<String, Option<String>>;

/// Raw as a run that starts now reads it: the version `at` of the store, else the last complete
/// one (MG-REQ-0757.2), with the raw token of each raw table of `inputs`, tables the models of
/// `read` read, and the hash of each of its seeds (MG-REQ-0711.1).
///
/// # Errors
///
/// Stops with the diagnostic of why the store cannot be read, and with
/// [`CycleError::NoDatabase`] without a DuckDB, unless nothing was ever loaded.
pub(crate) fn raw_read<'i>(
    ports: &CyclePorts<'_>,
    read: &ReadProject,
    inputs: impl IntoIterator<Item = &'i String>,
    at: Option<&VersionRef>,
) -> Result<RawRead, Stop> {
    let inputs: BTreeSet<String> = inputs
        .into_iter()
        .filter(|input| is_raw(input))
        .cloned()
        .collect();
    if inputs.is_empty() {
        return Ok(RawRead::default());
    }
    let (root, seeds) = (read.root.as_path(), &read.seeds.seeds);
    let Some(database) = ports.database else {
        let place = (ports.files, root);
        let tokens = TriggerCheck::tokens_before_loads(place, &read.configuration, seeds, &inputs);
        return Ok(RawRead {
            tokens: tokens.ok_or(CycleError::NoDatabase)?,
            ..RawRead::default()
        });
    };
    let secrets = ports.catalog_secrets();
    let check = TriggerCheck {
        database,
        files: ports.files,
        secrets: &secrets,
        root,
        configuration: &read.configuration,
    };
    Ok(check.raw(seeds, &inputs, at)?)
}

/// The last complete raw of `project`, and how the loads of the tables that are read by one of
/// `names`, or of all of them, go now.
///
/// # Errors
///
/// Stops with why the store cannot be read, and with [`CycleError::NoDatabase`] without a DuckDB.
pub(crate) fn states(
    ports: &CyclePorts<'_>,
    project: Loadable<'_>,
    names: Option<&BTreeSet<String>>,
) -> Result<(Option<CompleteRaw>, BTreeMap<String, TableState>), Stop> {
    let secrets = ports.catalog_secrets();
    let check = TriggerCheck {
        database: ports.needed_database()?,
        files: ports.files,
        secrets: &secrets,
        root: project.root,
        configuration: project.configuration,
    };
    Ok(check.states(project.seeds, names)?)
}
