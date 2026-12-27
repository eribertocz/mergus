//! `mergus preview <model> [--step <name>]` (MG-REQ-0680): a step on all the rows of its inputs.

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Preview, PreviewCell, PreviewColumn,
};
use mergus_contracts::{Diagnostic, Text, text};
use mergus_cycle::{CycleError, PreviewedStep, StepRequest, preview_step};
use mergus_project::{Parameters, read_configuration};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Opened};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{LIMIT, MODEL, OFFSET, PARAM, STEP};
use mergus_command::values::count;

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

/// What shows the output of a model on all its rows (MG-REQ-0680).
pub(crate) trait Refresh {
    /// Computes the last step of `model` in work and shows it, until the cancel token of
    /// `ports` is set: then it shows nothing and returns `None`. Either way it leaves no
    /// scratch (MG-REQ-1308.2). Returns the diagnostics of the preview otherwise.
    ///
    /// # Errors
    ///
    /// Fails when the project cannot be read, or the output cannot be written.
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CommandError>;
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

impl Refresh for LastStep<'_> {
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CommandError> {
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
                error @ (CommandError::Internal(_) | CommandError::Cycle(CycleError::Internal(_))),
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
    let mut found = preview_step(&ports.cycle(), &view, python.as_deref(), run, asked)?;
    let warnings = std::mem::take(&mut found.warnings);
    output.outcome(Outcome::Result(Box::new(CommandResult {
        preview: Some(result(asked, found)),
        ..no_result()
    })))?;
    Ok(warnings)
}

/// What `run_finished` says of `found`, the step `asked` for (MG-REQ-0680.4).
fn result(asked: &StepRequest<'_>, found: PreviewedStep) -> Preview {
    let columns = found.page.columns.into_iter().map(|column| PreviewColumn {
        name: column.name,
        r#type: column.data_type,
    });
    let cells = |row: Vec<Option<String>>| {
        let cells = row.into_iter();
        cells.map(|text| PreviewCell { text }).collect()
    };
    Preview {
        model: asked.model.to_owned(),
        step: found.step,
        columns: columns.collect(),
        row_count: i64::try_from(found.page.row_count).unwrap_or(i64::MAX),
        offset: i64::try_from(asked.offset).unwrap_or(i64::MAX),
        untrusted_rows: found.page.rows.into_iter().map(cells).collect(),
        parameters: found.parameters,
    }
}

/// The code of an invalid command line (MG-REQ-0297).
const INVALID_COMMAND: &str = "MG-1301";

/// `parameters` with the value of each `<name>=<value>` of `given`, the last one of a name
/// (MG-REQ-0697.1).
fn parameters_with(mut parameters: Parameters, given: &[&str]) -> Result<Parameters, Halt> {
    for given in given {
        let Some((name, value)) = given.split_once('=') else {
            let message = text!("runtime-not-a-parameter", option = PARAM, given = *given);
            return Err(Diagnostic::of_code(INVALID_COMMAND, message).into());
        };
        parameters = parameters.with_value(name, value).map_err(|error| {
            Diagnostic::of_code(error.code(), Text::verbatim(error.to_string()))
        })?;
    }
    Ok(parameters)
}

/// The rows `--limit` shows when it is not given (MG-REQ-0680.1).
const DEFAULT_LIMIT: u64 = 100;
