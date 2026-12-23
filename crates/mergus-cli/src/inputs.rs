//! The inputs of a run through `mergus-cycle`: raw and ops opened, the sources the plan
//! reads attached through their care (MG-REQ-0426), and the extractions stage 5 runs before
//! any segment (MG-REQ-0704); and the raw tokens a plan is made from (MG-REQ-0711).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_load::{
    CatalogSecrets, InputError, InputPorts, RunInputs, TriggerCheck, raw_off_sources,
    raw_retention, show_retention,
};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, ReadProject, Seed, Source, read_seeds};
use mergus_source::{AttachedSource, InspectError, SourceCare};

use crate::care::attach;
use crate::diagnostic::Diagnostic;
use crate::environment;
use crate::error::CliError;
use crate::models::Project;
use crate::run::Ports;
use crate::validate::collect;
use crate::work::{Context, is_raw, raw_input};

/// The inputs of `plan`, or the diagnostic of why they cannot be prepared; nothing is
/// extracted yet.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a failure without a code.
pub(crate) fn run_inputs<'a>(
    context: &Context<'a>,
    project: &'a ReadProject,
    plan: &Plan,
) -> Result<Result<RunInputs<'a>, Vec<Diagnostic>>, CliError> {
    let ports = context.ports;
    let input_ports = input_ports(context);
    let secrets = secrets(ports);
    let root = project.root.as_path();
    let mut attach = |source: &Source, care: &SourceCare| attached(context, root, source, care);
    match RunInputs::open(&input_ports, &secrets, project, plan, &mut attach) {
        Ok(inputs) => Ok(Ok(inputs)),
        Err(error) => Ok(Err(vec![of_input(&error)?])),
    }
}

/// `source` of the project at `root`, attached read-only with `care`.
fn attached(
    context: &Context<'_>,
    root: &Path,
    source: &Source,
    care: &SourceCare,
) -> Result<AttachedSource, StepFailure> {
    // What a load compares with raw spills into the run's scratch directory (MG-REQ-0460.1).
    let database = Some(context.database);
    match attach(context.ports, database, (root, source, care)) {
        Ok(Some(attached)) => Ok(attached),
        Ok(None) => {
            let error = InspectError::Unreachable {
                source_name: source.name.clone(),
                detail: "this version of Mergus extracts files, PostgreSQL and DuckDB".to_owned(),
            };
            Err(StepFailure {
                name: source.name.clone(),
                code: Some(error.code()),
                message: error.to_string(),
            })
        }
        Err(diagnostic) => Err(StepFailure {
            name: source.name.clone(),
            code: Some(diagnostic.code),
            message: diagnostic.message,
        }),
    }
}

/// The inputs of `plan` for a preview, which loads nothing: raw as the last loads left it
/// (MG-REQ-0680), or the diagnostic of why they cannot be read.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a failure without a code.
pub(crate) fn loaded_inputs<'a>(
    context: &Context<'a>,
    project: &'a ReadProject,
    plan: &Plan,
) -> Result<Result<RunInputs<'a>, Vec<Diagnostic>>, CliError> {
    let has_raw = zone_storage(&project.configuration)
        .iter()
        .any(|storage| storage.zone == Zone::Raw);
    let raw = match has_raw.then(|| raw_input(context, project)).transpose()? {
        Some(Err(diagnostic)) => return Ok(Err(vec![diagnostic])),
        Some(Ok(raw)) => Some(raw),
        None => None,
    };
    let input_ports = input_ports(context);
    let root = project.root.as_path();
    let mut attach = |source: &Source, care: &SourceCare| attached(context, root, source, care);
    match RunInputs::as_loaded(&input_ports, project, plan, raw.as_ref(), &mut attach) {
        Ok(inputs) => Ok(Ok(inputs)),
        Err(error) => Ok(Err(vec![of_input(&error)?])),
    }
}

/// The ports the inputs of a run use.
fn input_ports<'a>(context: &Context<'a>) -> InputPorts<'a> {
    let ports = context.ports;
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

/// The raw token of each raw table of `inputs`, the tables the models of the project at `root`
/// read, seen from the environment's `configuration`, and the hash of each of `seeds`
/// (MG-REQ-0711.1): those of the last loads, before a run extracts, or of its own loads after
/// (MG-REQ-0711.2). Or the diagnostic of why raw or ops cannot be read.
///
/// # Errors
///
/// Fails with [`CliError::NoDatabase`] without a DuckDB, unless nothing was ever loaded, and
/// with [`CliError::Internal`] for a failure without a code.
pub(crate) fn raw_tokens<'i>(
    ports: &Ports<'_>,
    (root, configuration): (&Path, &Configuration),
    seeds: &[Seed],
    inputs: impl IntoIterator<Item = &'i String>,
) -> Result<Result<Tokens, Diagnostic>, CliError> {
    let inputs: BTreeSet<String> = inputs
        .into_iter()
        .filter(|input| is_raw(input))
        .cloned()
        .collect();
    if inputs.is_empty() {
        return Ok(Ok(Tokens::new()));
    }
    let Some(database) = ports.database else {
        let place = (ports.files, root);
        return TriggerCheck::tokens_before_loads(place, configuration, seeds, &inputs)
            .map(Ok)
            .ok_or(CliError::NoDatabase);
    };
    let secrets = secrets(ports);
    let check = TriggerCheck {
        database,
        files: ports.files,
        secrets: &secrets,
        root,
        configuration,
    };
    match check.raw_tokens(seeds, &inputs) {
        Ok(tokens) => Ok(Ok(tokens)),
        Err(error) => of_input(&error).map(Err),
    }
}

/// The [`raw_tokens`] of `project`, seen from the environment of `ports`, as its last loads
/// left them, or the diagnostics of its seeds or of why they cannot be read.
///
/// # Errors
///
/// Fails as [`raw_tokens`] does, and when a seed cannot be read.
pub(crate) fn last_tokens(
    ports: &Ports<'_>,
    project: &Project,
    configuration: &Configuration,
) -> Result<Result<Tokens, Vec<Diagnostic>>, CliError> {
    let seen = environment::seen(ports, &project.root, configuration)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    let mut problems = Vec::new();
    let read = read_seeds(ports.files, &project.root, &seen);
    let Some(seeds) = collect(read, &mut problems)? else {
        return Ok(Err(problems));
    };
    if !seeds.problems.is_empty() {
        return Ok(Err(seeds
            .problems
            .iter()
            .map(Diagnostic::of_project)
            .collect()));
    }
    let inputs = project.models.iter().flat_map(|model| &model.inputs);
    Ok(
        raw_tokens(ports, (&project.root, &seen), &seeds.seeds, inputs)?
            .map_err(|diagnostic| vec![diagnostic]),
    )
}

/// One line per step of `plan` that reads a raw table or a seed, directly or through other
/// steps: a run extracts its sources first, so it may compute a step the plan skips
/// (MG-REQ-0711.2).
pub(crate) fn extracted_first(plan: &Plan) -> String {
    let mut fed: BTreeSet<&str> = BTreeSet::new();
    let mut text = String::new();
    // Each step comes after the steps it reads.
    for step in &plan.document().steps {
        let reads = |input: &String| is_raw(input) || fed.contains(input.as_str());
        if step.inputs.iter().any(reads) {
            fed.insert(&step.model);
            // Writing to a `String` cannot fail.
            let _ = writeln!(
                text,
                "{}: a run extracts its sources first and may compute it",
                step.model
            );
        }
    }
    text
}

/// The secrets of `cloud` catalogs, resolved through `ports`.
pub(crate) fn secrets<'a>(ports: &'a Ports<'_>) -> CatalogSecrets<'a> {
    CatalogSecrets {
        environment: ports.environment,
        keychain: ports.keychain,
        // The DuckLake adapters read their clock only to expire snapshots, which a run
        // never does.
        clock: Arc::new(RealClock::new()),
        witness: ports.witness,
    }
}

/// The diagnostic of `error`; an error without a code is a defect of Mergus.
pub(crate) fn of_input(error: &InputError) -> Result<Diagnostic, CliError> {
    error
        .code()
        .map(|code| Diagnostic::of_code(code, error.to_string()))
        .ok_or_else(|| CliError::Internal(error.to_string()))
}

/// What `mergus plan` prints about raw for a person: one line per source with
/// `raw = false` (MG-REQ-0517.2), then the retention raw is expired with, when a source keeps
/// raw (MG-REQ-0516.2).
pub(crate) fn raw_summary(configuration: &Configuration) -> String {
    let mut text = String::new();
    for source in raw_off_sources(configuration) {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "source {source}: raw = false");
    }
    if let Some(retention) = raw_retention(configuration) {
        let _ = writeln!(text, "raw retention: {}", show_retention(retention));
    }
    text
}
