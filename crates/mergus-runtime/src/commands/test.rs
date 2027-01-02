//! `mergus test [<selection>]` (MG-REQ-0660.1): the examples of the models, tried with their own code
//! on the rows that they give.

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{CommandResult, Location, TriedExample};
use mergus_cycle::{RunError, TriedModel, project_diagnostic, selected, try_examples};
use mergus_project::ProjectError;
use mergus_quality::Tried;

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::models::{self, Opened};
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::table::{EXCLUDE, SELECTION};

/// Tries the examples of the selected models, says how each one ended, and returns the diagnostic of
/// each one that is not met and of each model whose code could not compute one.
///
/// # Errors
///
/// Halts with every problem of the project, when the selection is invalid, when cancelled, and when
/// the output cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let run_id = output.run_id().to_owned();
    let words = invocation.values(SELECTION);
    let excluded = invocation.value(EXCLUDE);
    let Opened {
        view,
        python,
        asked,
    } = models::open(ports, &run_id, |view| {
        Ok(selected(&ports.cycle(), view, &words, excluded)?)
    })?;
    let models = asked.into_keys().collect();
    let run = (run_id.as_str(), &ports.cancel);
    let found = try_examples(&ports.cycle(), &view, python.as_deref(), run, &models)?;
    let mut diagnostics = Vec::new();
    let mut examples = Vec::new();
    for TriedModel { model, path, tried } in found {
        match tried {
            Ok(tried) => {
                let failed = tried.iter().filter(|it| !it.is_met());
                let faults = failed.map(|it| ProjectError::Pauta(it.fault(&path)));
                diagnostics.extend(faults.map(|fault| project_diagnostic(&fault)));
                examples.extend(tried.into_iter().map(|it| said(&model, &path, it)));
            }
            Err(failure) => {
                let diagnostic = RunError::Step(failure).diagnostic();
                diagnostics.push(diagnostic.map_err(CommandError::from)?);
            }
        }
    }
    output.outcome(Outcome::Result(Box::new(CommandResult {
        examples: Some(examples),
        ..no_result()
    })))?;
    Ok(diagnostics)
}

/// What `run_finished` says of `tried`, an example of `model`, whose declaration is at `path`.
fn said(model: &str, path: &str, tried: Tried) -> TriedExample {
    TriedExample {
        model: model.to_owned(),
        met: tried.is_met(),
        name: tried.example,
        location: Location {
            file: path.to_owned(),
            line: i64::try_from(tried.line).unwrap_or(i64::MAX),
            column: None,
        },
        missing: tried.difference.missing,
        extra: tried.difference.extra,
    }
}
