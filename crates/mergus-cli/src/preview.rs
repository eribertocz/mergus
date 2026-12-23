//! `mergus preview <model> [--step <name>]` (MG-REQ-0680): a step on all the rows of its inputs.

mod shown;

use mergus_contracts::Diagnostic;
use mergus_cycle::{CycleError, StepRequest, preview_step};
use mergus_project::{Parameters, read_configuration};

use crate::args::Invocation;
use crate::commands::{LIMIT, MODEL, OFFSET, PARAM, STEP};
use crate::error::CliError;
use crate::halt::Halt;
use crate::limits::count;
use crate::models::{self, Opened};
use crate::output::Output;
use crate::project;
use crate::run::Ports;

/// Shows the step `invocation` names, the last one of its model by default, and returns the
/// warnings.
///
/// # Errors
///
/// Halts when cancelled, when the project cannot be found or read, it has no such model or step, no DuckDB is
/// available, or the rows cannot be reported.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let number = |option| invocation.value(option).and_then(count);
    let asked = StepRequest {
        model: invocation.value(MODEL).unwrap_or_default(),
        step: invocation.value(STEP),
        offset: number(OFFSET).unwrap_or_default(),
        limit: number(LIMIT).unwrap_or(DEFAULT_LIMIT),
    };
    let given = invocation.values(PARAM);
    shown(ports, &asked, &given, output)
}

/// The preview `mergus dev` refreshes (MG-REQ-1308): the last step of a model, as `mergus
/// preview <model>` shows it, with the parameters `--param` gave (MG-REQ-0697).
pub(crate) struct LastStep<'a> {
    given: Vec<&'a str>,
}

impl<'a> LastStep<'a> {
    /// The preview of `invocation`.
    pub(crate) fn new(invocation: &'a Invocation) -> Self {
        Self {
            given: invocation.values(PARAM),
        }
    }

    /// Checks the parameters given, so that `dev` fails at its start (MG-REQ-0697.1); not when
    /// the configuration cannot be read, which `dev` shows.
    ///
    /// # Errors
    ///
    /// Halts with a parameter it cannot use, and when the project cannot be found.
    pub(crate) fn check(&self, ports: &Ports<'_>) -> Result<(), Halt> {
        let root = project::find(ports.environment, ports.files)?;
        let Ok(configuration) = read_configuration(ports.files, &root) else {
            return Ok(());
        };
        let Ok(seen) = configuration.for_environment(ports.env) else {
            return Ok(());
        };
        parameters_with(seen.parameters, &self.given).map(|_| ())
    }
}

impl crate::dev::Preview for LastStep<'_> {
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CliError> {
        let asked = StepRequest {
            model,
            step: None,
            offset: 0,
            limit: DEFAULT_LIMIT,
        };
        match shown(ports, &asked, &self.given, output) {
            Ok(diagnostics) | Err(Halt::Refused(diagnostics)) => Ok(Some(diagnostics)),
            Err(Halt::Cancelled) => Ok(None),
            // The output that cannot be written, or a defect of Mergus: nothing to watch for.
            Err(Halt::Failed(
                error @ (CliError::Internal(_) | CliError::Cycle(CycleError::Internal(_))),
            )) => Err(error),
            Err(Halt::Failed(error)) => Ok(Some(vec![Diagnostic::from(&error)])),
        }
    }
}

/// Reads the project, computes the step `asked` with the parameters `given` and reports it;
/// returns the warnings.
fn shown(
    ports: &Ports<'_>,
    asked: &StepRequest<'_>,
    given: &[&str],
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let run_id = output.run_id().to_owned();
    let opened = models::open(ports, &run_id, |view| {
        Ok(asked.found(&ports.cycle(), &view.read).map(|_| ())?)
    });
    let Opened {
        mut view, python, ..
    } = match opened {
        Err(Halt::Failed(_)) if ports.cancel.is_cancelled() => return Err(Halt::Cancelled),
        opened => opened?,
    };
    let parameters = std::mem::take(&mut view.read.configuration.parameters);
    view.read.configuration.parameters = parameters_with(parameters, given)?;
    let run = (run_id.as_str(), &ports.cancel);
    let found = preview_step(&ports.cycle(), &view, python.as_deref(), run, asked)?;
    shown::report(output, asked.model, asked.offset, &found)?;
    Ok(found.warnings)
}

/// The code of an invalid command line (MG-REQ-0297).
const INVALID_COMMAND: &str = "MG-1301";

/// `parameters` with the value of each `<name>=<value>` of `given`, the last one of a name
/// (MG-REQ-0697.1).
fn parameters_with(mut parameters: Parameters, given: &[&str]) -> Result<Parameters, Halt> {
    for given in given {
        let Some((name, value)) = given.split_once('=') else {
            let message = format!("`{PARAM}`: `{given}` is not `<name>=<value>`");
            return Err(Diagnostic::of_code(INVALID_COMMAND, message).into());
        };
        parameters = parameters
            .with_value(name, value)
            .map_err(|error| Diagnostic::of_code(error.code(), error.to_string()))?;
    }
    Ok(parameters)
}

/// The rows `--limit` shows when it is not given (MG-REQ-0680.1).
const DEFAULT_LIMIT: u64 = 100;
