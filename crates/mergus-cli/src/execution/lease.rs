//! The publisher lease of a command that moves a pointer (MG-REQ-0734): taken after its run
//! lock and before it changes anything, renewed while it works, removed by its finalizer.

use std::path::Path;

use mergus_runtime::{Held, LeaseError, Taker, acquire, gold_catalog};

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
    let Some(gold) = gold else {
        return Ok(Ok(None));
    };
    let taker = Taker {
        run_id: run_id.to_owned(),
        command: invocation.command.name().to_owned(),
        host: ports.environment.host_name().unwrap_or_default(),
        project: root.to_path_buf(),
        pid: ports.spawner.own_id(),
    };
    let catalog = gold_catalog(ports.files, root, gold);
    match acquire(catalog, ports.files, ports.clock, ports.env, taker) {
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
/// (MG-REQ-0734.7); a failure is a warning.
pub(crate) fn release(held: Option<Held<'_>>) -> Vec<Diagnostic> {
    let Some(held) = held else {
        return Vec::new();
    };
    match held.release() {
        Ok(()) => Vec::new(),
        Err(error) => vec![Diagnostic {
            warning: true,
            ..Diagnostic::of_code(mergus_runtime::LEASE_LOST, error.to_string())
        }],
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
