//! The inputs of a run through `mergus-runtime`: raw and ops opened, the sources the plan
//! reads attached through their care (MG-REQ-0426), and the extractions stage 5 runs before
//! any segment (MG-REQ-0704).

use std::sync::Arc;

use mergus_plan::Plan;
use mergus_ports::real::RealClock;
use mergus_project::Source;
use mergus_runtime::{CatalogSecrets, InputError, InputPorts, ReadProject, RunInputs, StepFailure};
use mergus_source::SourceCare;

use crate::care::attach;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::ENVIRONMENT;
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
        environment: ENVIRONMENT,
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
