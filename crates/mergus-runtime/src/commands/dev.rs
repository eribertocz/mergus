//! `mergus dev` (MG-REQ-1308): watches the files of the project, runs stages 1 to 4 again
//! after each save, and refreshes the preview of each saved model. It publishes nothing, and
//! never loads raw.

pub(crate) mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::thread;

use mergus_ports::{CancelToken, Clock};

use watch::{POLL, Saved, Watched};

use crate::commands::args::Invocation;
use crate::commands::diagnostic::group;
use crate::commands::environment::undeclared;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::preview::{LastStep, Refresh};
use crate::commands::project;
use crate::commands::run::check;
use mergus_contracts::Diagnostic;

/// Runs `dev` for `invocation`, showing the last step of each saved model.
///
/// # Errors
///
/// Halts with a parameter it cannot use, when the project cannot be watched, and when the
/// output cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let preview = LastStep::new(invocation);
    preview.check(ports)?;
    dev(ports, invocation, &preview, output)?;
    Ok(Vec::new())
}

/// Runs `dev` until Ctrl-C, which is how it ends: with success, whatever the project held
/// (MG-REQ-1308.2). The project is checked at the start and after each save; a model saved
/// while the project has errors is shown once they are gone.
///
/// # Errors
///
/// Fails when there is no project, or the output cannot be written.
pub(crate) fn dev(
    ports: &Ports<'_>,
    invocation: &Invocation,
    preview: &dyn Refresh,
    output: &mut Output<'_>,
) -> Result<(), CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut watched = Watched::new(ports.files, &root);
    // The models saved whose output was not shown yet, by their files.
    let mut waiting = BTreeSet::new();
    let mut saved = Some(Saved::default());
    while !ports.cancel.is_cancelled() {
        if let Some(saved) = saved.take() {
            waiting.extend(saved.files);
            if let Some(models) = checked(ports, invocation, output)? {
                // A file that is not a model, or no longer one, has no output.
                waiting.retain(|file| models.contains_key(file));
                show(ports, (&watched, &models), preview, &mut waiting, output)?;
            }
        }
        if ports.cancel.is_cancelled() {
            break;
        }
        saved = watched.saved();
        if saved.is_none() {
            ports.clock.sleep(POLL);
        }
    }
    Ok(())
}

/// Runs stages 1 to 4 and shows what they found: the models by their files when the project
/// has no error, `None` otherwise.
fn checked(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Option<BTreeMap<String, String>>, CommandError> {
    let found = match undeclared(ports) {
        Ok(None) => check(ports, invocation, output.run_id()),
        Ok(Some(diagnostic)) => Err(diagnostic.into()),
        Err(error) => Err(error.into()),
    };
    // Ctrl-C can stop the check itself, which then has nothing to say.
    if ports.cancel.is_cancelled() {
        return Ok(None);
    }
    let diagnostics = match found {
        Ok(models) => {
            output.progress(&format!("{}: no errors", counted(models.len())))?;
            return Ok(Some(models));
        }
        Err(Halt::Cancelled) => return Ok(None),
        Err(Halt::Refused(diagnostics)) => diagnostics,
        Err(Halt::Failed(error)) => vec![Diagnostic::from(&error)],
    };
    shown(diagnostics, output).map(|()| None)
}

/// `count` models, in words.
fn counted(count: usize) -> String {
    match count {
        1 => "1 model".to_owned(),
        _ => format!("{count} models"),
    }
}

/// Shows `diagnostics`, grouped by file (MG-REQ-1323), without ending the command.
fn shown(diagnostics: Vec<Diagnostic>, output: &mut Output<'_>) -> Result<(), CommandError> {
    for diagnostic in &group(diagnostics) {
        output.diagnostic(diagnostic)?;
    }
    Ok(())
}

/// Shows the output of each model of `waiting`, and takes it out once it was shown. Ctrl-C
/// and a new save both cancel the preview under way: after a save, what it computes is no
/// longer what the files say, and the project is checked first.
fn show(
    ports: &Ports<'_>,
    (watched, models): (&Watched<'_>, &BTreeMap<String, String>),
    preview: &dyn Refresh,
    waiting: &mut BTreeSet<String>,
    output: &mut Output<'_>,
) -> Result<(), CommandError> {
    while let Some(file) = waiting.first().cloned() {
        let stop = CancelToken::new();
        let stopping = ports.with_cancel(stop.clone());
        let model = models.get(&file).map_or(file.as_str(), String::as_str);
        let found = until(ports, watched, &stop, || {
            preview.refresh(&stopping, model, output)
        });
        let Some(diagnostics) = found? else {
            break;
        };
        shown(diagnostics, output)?;
        waiting.remove(&file);
        if stop.is_cancelled() {
            break;
        }
    }
    Ok(())
}

/// Runs `work` and returns what it returns, while `stop` is set as soon as Ctrl-C is pressed
/// or a file of `watched` is saved.
fn until<T>(
    ports: &Ports<'_>,
    watched: &Watched<'_>,
    stop: &CancelToken,
    work: impl FnOnce() -> T,
) -> T {
    let ended = CancelToken::new();
    let (clock, cancel): (&dyn Clock, _) = (ports.clock, &ports.cancel);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !ended.is_cancelled() && !stop.is_cancelled() {
                if cancel.is_cancelled() || watched.changed() {
                    stop.cancel();
                } else {
                    clock.sleep(POLL);
                }
            }
        });
        let done = work();
        ended.cancel();
        done
    })
}

/// The path of `file` relative to `root`, with `/` between its names.
fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
