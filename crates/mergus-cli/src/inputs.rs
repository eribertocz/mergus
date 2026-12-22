//! The inputs of a run through `mergus-runtime`: raw and ops opened, the sources the plan
//! reads attached through their care (MG-REQ-0426), and the extractions stage 5 runs before
//! any segment (MG-REQ-0704).

use std::fmt::Write as _;
use std::sync::Arc;

use mergus_plan::Plan;
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, Source};
use mergus_runtime::{
    CatalogSecrets, InputError, InputPorts, ReadProject, RunInputs, StepFailure, raw_off_sources,
    raw_retention, show_retention,
};
use mergus_source::SourceCare;

use crate::care::attach;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::work::Context;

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
    let input_ports = InputPorts {
        database: context.database,
        files: ports.files,
        clock: ports.clock,
        random: ports.random,
        environment: ports.env,
    };
    let secrets = CatalogSecrets {
        environment: ports.environment,
        keychain: ports.keychain,
        // The DuckLake adapters read their clock only to expire snapshots, which a run
        // never does.
        clock: Arc::new(RealClock::new()),
        witness: ports.witness,
    };
    let root = project.root.as_path();
    let mut attach = |source: &Source, care: &SourceCare| match attach(ports, root, source, care) {
        Ok(Some(attached)) => Ok(attached),
        Ok(None) => Err(StepFailure {
            name: source.name.clone(),
            code: None,
            message: format!(
                "internal error: source `{}` is not a database DuckDB reads, which a run does not extract yet",
                source.name
            ),
        }),
        Err(diagnostic) => Err(StepFailure {
            name: source.name.clone(),
            code: Some(diagnostic.code),
            message: diagnostic.message,
        }),
    };
    match RunInputs::open(&input_ports, &secrets, project, plan, &mut attach) {
        Ok(inputs) => Ok(Ok(inputs)),
        Err(error) => Ok(Err(vec![of_input(&error)?])),
    }
}

/// The diagnostic of `error`; an error without a code is a defect of Mergus.
fn of_input(error: &InputError) -> Result<Diagnostic, CliError> {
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
