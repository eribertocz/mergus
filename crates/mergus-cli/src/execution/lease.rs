//! The publisher lease of a command that moves a pointer (MG-REQ-0734): taken after its run
//! lock and before it changes anything, renewed while it works, removed by its finalizer.

use std::path::Path;

use mergus_project::Configuration;
use mergus_runtime::{Held, LeaseError, RunLock, Taker, Zone, acquire, gold_catalog, zone_storage};

use crate::args::Invocation;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::run::Ports;

/// The lease the command `invocation` of the run `run_id` takes on the environment of `ports`,
/// in the gold at `gold` of the project at `root`; `None` without a `[gold]`
/// (MG-REQ-0734.1), or the `MG-0713` diagnostic of a live lease of another command
/// (MG-REQ-0734.5).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn take<'a>(
    ports: &'a Ports<'_>,
    invocation: &Invocation,
    root: &Path,
    gold: Option<&str>,
    run_id: &str,
) -> Result<Result<Option<Held<'a>>, Box<Diagnostic>>, CliError> {
    let command = invocation.command.name();
    take_on(ports, (command, ports.env, run_id), root, gold)
}

/// The run lock of a command and its lease, `None` without a `[gold]`.
pub(crate) type Locked<'a> = (RunLock<'a>, Option<Held<'a>>);

/// The run lock and the lease of `command`, run `run_id`, which moves the pointer of
/// `environment`, whose configuration is `configuration` (MG-REQ-0734.1): `promote` and
/// `rollback` take the run lock of MG-REQ-0503.3 first, then the lease; the lease is `None`
/// without a `[gold]`. Or the diagnostic of a lock or lease another command holds.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn lock_and_take<'a>(
    ports: &'a Ports<'_>,
    (command, environment, run_id): (&str, &str, &str),
    root: &Path,
    configuration: &Configuration,
) -> Result<Result<Locked<'a>, Box<Diagnostic>>, CliError> {
    let lock = match RunLock::take(ports.files, root, run_id) {
        Ok(lock) => lock,
        Err(error) => {
            let code = error
                .code()
                .ok_or_else(|| CliError::Internal(error.to_string()))?;
            return Ok(Err(Box::new(Diagnostic::of_code(code, error.to_string()))));
        }
    };
    let gold = zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .map(|storage| storage.location);
    let held = take_on(ports, (command, environment, run_id), root, gold.as_deref())?;
    Ok(held.map(|held| (lock, held)))
}

fn take_on<'a>(
    ports: &'a Ports<'_>,
    (command, environment, run_id): (&str, &str, &str),
    root: &Path,
    gold: Option<&str>,
) -> Result<Result<Option<Held<'a>>, Box<Diagnostic>>, CliError> {
    let Some(gold) = gold else {
        return Ok(Ok(None));
    };
    let taker = Taker {
        run_id: run_id.to_owned(),
        command: command.to_owned(),
        host: ports.environment.host_name().unwrap_or_default(),
        project: root.to_path_buf(),
        pid: ports.spawner.own_id(),
    };
    let catalog = gold_catalog(ports.files, root, gold);
    match acquire(catalog, ports.files, ports.clock, environment, taker) {
        Ok(held) => Ok(Ok(Some(held))),
        Err(error) => diagnostic(&error).map(|diagnostic| Err(Box::new(diagnostic))),
    }
}

/// Runs `body` while the lease, if any, is renewed every 30 seconds (MG-REQ-0734.3).
pub(crate) fn renewing<R>(held: Option<&Held<'_>>, body: impl FnOnce() -> R) -> R {
    match held {
        Some(held) => held.renewing(body),
        None => body(),
    }
}

/// Removes the lease, if any, while the command still holds the version it wrote last
/// (MG-REQ-0734.7); a failure is a warning (see [`removal`]).
pub(crate) fn release(held: Option<Held<'_>>) -> Vec<Diagnostic> {
    let Some(held) = held else {
        return Vec::new();
    };
    held.release()
        .err()
        .map(|error| removal(&error))
        .into_iter()
        .collect()
}

/// The warning of a lease that could not be removed, with the code of what failed: the run
/// did not lose its lease, and the lease left behind expires (MG-REQ-0734.4).
pub(crate) fn removal(error: &LeaseError) -> Diagnostic {
    let failed = match error.code() {
        Some(code) => Diagnostic::of_code(code, error.to_string()),
        None => Diagnostic::of_cli(&CliError::Unreadable(error.to_string())),
    };
    Diagnostic {
        warning: true,
        ..failed
    }
}

/// The diagnostic of a lease that cannot be taken.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the catalog failed.
pub(crate) fn diagnostic(error: &LeaseError) -> Result<Diagnostic, CliError> {
    error
        .code()
        .map(|code| Diagnostic::of_code(code, error.to_string()))
        .ok_or_else(|| CliError::Unreadable(error.to_string()))
}

/// What an action run under a lease returned, with the warnings of the release.
pub(crate) type Leased<T> = (T, Vec<Diagnostic>);

/// Runs `action`, which moves the pointer of `environment`, under the run lock and the lease
/// of `command`, run `run_id` (MG-REQ-0734.1): the lease is renewed immediately before, and
/// removed after. Returns what `action` returned with the warnings of the release, or the
/// diagnostic of a lock or lease another command holds, or of a lease lost.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn under_lease<T>(
    ports: &Ports<'_>,
    holder: (&str, &str, &str),
    root: &Path,
    configuration: &Configuration,
    action: impl FnOnce() -> T,
) -> Result<Result<Leased<T>, Box<Diagnostic>>, CliError> {
    let (lock, held) = match lock_and_take(ports, holder, root, configuration)? {
        Ok(taken) => taken,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    if let Some(Err(error)) = held
        .as_ref()
        .map(mergus_runtime::PointerLease::renew_before_move)
    {
        return Ok(Err(Box::new(diagnostic(&error)?)));
    }
    let done = action();
    let warnings = release(held);
    drop(lock);
    Ok(Ok((done, warnings)))
}
