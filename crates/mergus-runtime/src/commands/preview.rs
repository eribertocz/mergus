//! `mergus preview <model> [--step <name>]` (MG-REQ-0680): a step on all the rows of its inputs.

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Preview, PreviewCell, PreviewColumn,
};
use mergus_cycle::{CycleError, PreviewedStep, StepRequest, Version, preview_step, version_at};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Opened};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::table::{AT, LIMIT, MODEL, OFFSET, STEP};
use crate::commands::versions::said;
use mergus_command::values::{count, version};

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
        at: None,
    };
    shown(ports, (&asked, invocation.value(AT)), output)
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
/// preview <model>` shows it.
pub(crate) struct LastStep;

impl Refresh for LastStep {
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
            at: None,
        };
        match shown(ports, (&asked, None), output) {
            Ok(diagnostics) | Err(Halt::Refused(diagnostics) | Halt::Impossible(diagnostics)) => {
                Ok(Some(diagnostics))
            }
            Err(Halt::Cancelled) => Ok(None),
            // The output that cannot be written, or a defect of Mergus: nothing to watch for.
            Err(Halt::Failed(
                error @ (CommandError::Internal(_) | CommandError::Cycle(CycleError::Internal(_))),
            )) => Err(error),
            Err(Halt::Failed(error)) => Ok(Some(vec![Diagnostic::from(&error)])),
        }
    }
}

/// Reads the project, computes the step `asked` on the tables of now, or of the version of the store
/// that `at` names (MG-REQ-0680.5), and reports it; returns the warnings.
fn shown(
    ports: &Ports<'_>,
    (asked, at): (&StepRequest<'_>, Option<&str>),
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let run_id = output.run_id().to_owned();
    let opened = models::open(ports, &run_id, |view| {
        Ok(asked.found(&ports.cycle(), &view.read).map(|_| ())?)
    });
    let Opened { view, python, .. } = match opened {
        Err(Halt::Failed(_)) if ports.cancel.is_cancelled() => return Err(Halt::Cancelled),
        opened => opened?,
    };
    let named = at.and_then(|at| Some((at, version(at)?)));
    let version = match &named {
        Some((at, name)) => Some(version_at(&ports.cycle(), &view.read, (at, name))?),
        None => None,
    };
    let asked = &StepRequest {
        at: version.as_ref().map(|version| version.number),
        ..*asked
    };
    let run = (run_id.as_str(), &ports.cancel);
    let mut found = preview_step(&ports.cycle(), &view, python.as_deref(), run, asked)?;
    let warnings = std::mem::take(&mut found.warnings);
    output.outcome(Outcome::Result(Box::new(CommandResult {
        preview: Some(result((asked, version), found)),
        ..no_result()
    })))?;
    Ok(warnings)
}

/// What `run_finished` says of `found`, the step `asked` for (MG-REQ-0680.4).
fn result((asked, version): (&StepRequest<'_>, Option<Version>), found: PreviewedStep) -> Preview {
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
        parameters: Vec::new(),
        version: version.map(said),
        untrusted_rows: found.page.rows.into_iter().map(cells).collect(),
    }
}

/// The rows `--limit` shows when it is not given (MG-REQ-0680.1).
const DEFAULT_LIMIT: u64 = 100;
