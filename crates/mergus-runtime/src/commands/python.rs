//! The Python of the Polars steps: the managed environment of this version of Mergus, kept in
//! the cache and shared by every project (MG-REQ-0681), or the interpreter `project.toml`
//! sets (MG-REQ-0682); and `mergus python status`, `install` and `remove` (MG-REQ-0683).

use std::path::{Path, PathBuf};

use mergus_contracts::generated::mergus_events_v1::{CommandResult, PythonEnvironment};
use mergus_engine_polars::{Managed, PythonError, RemoveError, child_environment};
use mergus_ports::{PortError, Python};
use mergus_project::{Layout, ModelLanguage, read_configuration, read_layout};

use crate::Outcome;
use crate::commands::error::CommandError;
use crate::commands::name::VERSION;
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::Command;
use crate::commands::validate::collect;
use mergus_contracts::{Diagnostic, Told};

/// The managed environment of the project at `root`, or of no project (MG-REQ-0683.5).
fn managed<'p>(ports: &'p Ports<'_>, root: Option<&Path>) -> Result<Managed<'p>, PythonError> {
    let cache = root
        .and_then(|root| project::cache_of(ports.files, root))
        .or_else(|| Some(ports.environment.cache_dir()?.join("mergus")))
        .ok_or(PythonError::NoCache)?;
    Ok(Managed {
        files: ports.files,
        python: ports.python,
        clock: ports.clock,
        cancel: &ports.cancel,
        version: VERSION,
        cache,
    })
}

/// The environment variables of a child.
type Variables = Vec<(String, String)>;

/// The Python that runs the Polars steps of the project at `root`, whose children get the
/// environment `env`: the configured interpreter when its `polars` is the recorded one
/// (MG-REQ-0682), else the managed environment, created when it is missing, incomplete or
/// different (MG-REQ-0681.4).
///
/// # Errors
///
/// Fails with [`CommandError::Python`] when neither can be used.
pub(crate) fn ready(
    ports: &Ports<'_>,
    root: &Path,
    env: Variables,
) -> Result<Box<dyn Python>, CommandError> {
    if let Some(interpreter) = configured(ports, root, &env)? {
        return open(ports, &interpreter, env);
    }
    let managed = managed(ports, Some(root))?;
    managed.install(&env)?;
    open(ports, &managed.interpreter(), env)
}

/// As [`ready`], but it creates nothing: for a command that only reads.
///
/// # Errors
///
/// Fails as [`ready`] does, and when the managed environment would have to be created.
pub(crate) fn existing(
    ports: &Ports<'_>,
    root: &Path,
    env: Variables,
) -> Result<Box<dyn Python>, CommandError> {
    if let Some(interpreter) = configured(ports, root, &env)? {
        return open(ports, &interpreter, env);
    }
    let managed = managed(ports, Some(root))?;
    if !managed.is_right(&env) {
        let directory = managed.directory().display().to_string();
        return Err(PythonError::NotInstalled(directory).into());
    }
    open(ports, &managed.interpreter(), env)
}

/// The error of a port failure: with no code, a defect of Mergus (MG-REQ-0153.3).
pub(crate) fn failed(error: PortError) -> CommandError {
    match error.code() {
        Some(_) => CommandError::Port(error),
        None => CommandError::Internal(error.text()),
    }
}

fn open(
    ports: &Ports<'_>,
    interpreter: &Path,
    env: Variables,
) -> Result<Box<dyn Python>, CommandError> {
    ports.python.open(interpreter, env).map_err(failed)
}

/// The interpreter `project.toml` sets, once it is known to have the recorded `polars`
/// (MG-REQ-0682); `None` when it sets none.
fn configured(
    ports: &Ports<'_>,
    root: &Path,
    env: &[(String, String)],
) -> Result<Option<PathBuf>, CommandError> {
    let configuration = read_configuration(ports.files, root)
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    let Some(given) = configuration.python_interpreter() else {
        return Ok(None);
    };
    let path = root.join(given);
    let recorded = ports.python.recorded().polars;
    let interpreter = given.to_owned();
    match ports.python.versions(&path, env) {
        Ok(found) if found.polars == recorded => Ok(Some(path)),
        Ok(found) => Err(PythonError::Mismatch {
            interpreter,
            found: found.polars,
            version: VERSION.to_owned(),
            recorded,
        }
        .into()),
        Err(error) => Err(PythonError::Unusable {
            interpreter,
            detail: error.text(),
            recorded,
        }
        .into()),
    }
}

/// The number of `.py` models of `layout`, each of which has a Polars step.
pub(crate) fn polars_models(layout: &Layout) -> usize {
    let python = |model: &&mergus_project::Model| model.language == ModelLanguage::Python;
    layout.models.iter().filter(python).count()
}

/// Runs `mergus python status`, `install` or `remove` (MG-REQ-0683), in a project or without
/// one (MG-REQ-0683.5).
///
/// # Errors
///
/// Returns the diagnostics of the layout when it is not valid; fails when the environment
/// cannot be created or removed.
pub(crate) fn command(
    ports: &Ports<'_>,
    command: Command,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let root = match project::find(ports.environment, ports.files) {
        Ok(root) => Some(root),
        Err(CommandError::ProjectNotFound { .. }) => None,
        Err(error) => return Err(error),
    };
    let mut diagnostics = Vec::new();
    let mut models = 0;
    if let Some(root) = &root {
        let Some(layout) = collect(read_layout(ports.files, root), &mut diagnostics)? else {
            return Ok(diagnostics);
        };
        models = polars_models(&layout);
    }
    let managed = managed(ports, root.as_deref())?;
    let env = child_environment(&managed.cache.display().to_string(), ports.environment);
    match command {
        Command::PythonInstall => managed.install(&env)?,
        Command::PythonRemove => managed.remove().map_err(not_removed)?,
        _ => {}
    }
    let shown = show(&managed, &env, models);
    output.outcome(Outcome::Result(Box::new(CommandResult {
        python: Some(shown),
        ..no_result()
    })))?;
    Ok(diagnostics)
}

/// Why the managed environment is still there.
fn not_removed(error: RemoveError) -> CommandError {
    match error {
        RemoveError::NotCreated(error) => error.into(),
        RemoveError::Unwritable(path, error) => CommandError::Unwritable {
            path: path.display().to_string(),
            message: error.text(),
        },
    }
}

/// The environment `managed` as it is now, for a project with `models` models with a Polars step.
fn show(managed: &Managed<'_>, env: &[(String, String)], models: usize) -> PythonEnvironment {
    let found = managed.versions(env);
    let bytes = found.as_ref().map(|_| managed.size());
    let (python, polars) = found.map(|found| (found.python, found.polars)).unzip();
    PythonEnvironment {
        exists: python.is_some(),
        path: managed.directory().display().to_string(),
        polars_models: i64::try_from(models).unwrap_or(i64::MAX),
        python_version: python,
        polars_version: polars,
        bytes: bytes.map(|bytes| i64::try_from(bytes).unwrap_or(i64::MAX)),
    }
}
