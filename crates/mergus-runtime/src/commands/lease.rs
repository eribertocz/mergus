//! The publisher lease of a command that moves a pointer (MG-REQ-0734): taken after its run
//! lock and before it changes anything, renewed while it works, removed by its finalizer.

use std::path::Path;

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_cycle::RunLock;
use mergus_project::Configuration;
use mergus_publish::{Held, LeaseError, Taker, acquire, gold_catalog};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use mergus_contracts::{Diagnostic, Text, Told};

/// The lease the command `invocation` of the run `run_id` takes on the environment of `ports`,
/// in the gold at `gold` of the project at `root`; `None` without a `[gold]`
/// (MG-REQ-0734.1), or the `MG-0713` diagnostic of a live lease of another command
/// (MG-REQ-0734.5).
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn take<'a>(
    ports: &'a Ports<'_>,
    invocation: &Invocation,
    root: &Path,
    gold: Option<&str>,
    run_id: &str,
) -> Result<Result<Option<Held<'a>>, Box<Diagnostic>>, CommandError> {
    let command = invocation.command.name();
    take_on(ports, (command, ports.env, run_id), root, gold)
}

/// The run lock of a command, `None` when it holds it already, and its lease, `None` without
/// a `[gold]`.
pub(crate) type Locked<'a> = (Option<RunLock<'a>>, Option<Held<'a>>);

/// The run lock and the lease of `command`, run `run_id`, which moves the pointer of
/// `environment`, whose configuration is `configuration` (MG-REQ-0734.1): `promote` and
/// `rollback` take the run lock of MG-REQ-0503.3 first, then the lease; the lease is `None`
/// without a `[gold]`. A command that ran a run already, as `promote` that runs its source
/// again, holds the lock of that run until its finalizer (`locked`). Or the diagnostic of a
/// lock or lease another command holds.
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn lock_and_take<'a>(
    ports: &'a Ports<'_>,
    (command, environment, run_id): (&str, &str, &str),
    (root, locked): (&Path, bool),
    configuration: &Configuration,
) -> Result<Result<Locked<'a>, Box<Diagnostic>>, CommandError> {
    let lock = if locked {
        None
    } else {
        match RunLock::take(ports.files, root, run_id) {
            Ok(lock) => Some(lock),
            Err(error) => {
                let code = error
                    .code()
                    .ok_or_else(|| CommandError::Internal(error.text()))?;
                return Ok(Err(Box::new(Diagnostic::of_code(
                    code,
                    Text::verbatim(error.to_string()),
                ))));
            }
        }
    };
    let gold = gold_of(configuration);
    let held = take_on(ports, (command, environment, run_id), root, gold.as_deref())?;
    Ok(held.map(|held| (lock, held)))
}

/// The location of the gold of `configuration`, if it has one.
fn gold_of(configuration: &Configuration) -> Option<String> {
    zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .map(|storage| storage.location)
}

fn take_on<'a>(
    ports: &'a Ports<'_>,
    (command, environment, run_id): (&str, &str, &str),
    root: &Path,
    gold: Option<&str>,
) -> Result<Result<Option<Held<'a>>, Box<Diagnostic>>, CommandError> {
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

/// The warning of a lease that could not be removed, with the code of what failed: the run
/// did not lose its lease, and the lease left behind expires (MG-REQ-0734.4).
pub(crate) fn removal(error: &LeaseError) -> Diagnostic {
    let failed = match error.code() {
        Some(code) => Diagnostic::of_code(code, Text::verbatim(error.to_string())),
        None => Diagnostic::from(&CommandError::Unreadable(error.text())),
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
/// Fails with [`CommandError::Unreadable`] when the catalog failed.
pub(crate) fn diagnostic(error: &LeaseError) -> Result<Diagnostic, CommandError> {
    error
        .code()
        .map(|code| Diagnostic::of_code(code, Text::verbatim(error.to_string())))
        .ok_or_else(|| CommandError::Unreadable(error.text()))
}

/// Runs `action`, which moves the pointer of `environment`, under the run lock and the lease
/// of `command`, run `run_id` (MG-REQ-0734.1): the lease is renewed immediately before. The
/// finalizer of `output` removes the lease and the run lock after the journal load and the
/// report (MG-REQ-1102.6). Returns what `action` returned, or the diagnostic of a lock or
/// lease another command holds, or of a lease lost.
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn under_lease<T>(
    ports: &Ports<'_>,
    holder: (&str, &str, &str),
    (root, configuration): (&Path, &Configuration),
    output: &mut Output<'_>,
    action: impl FnOnce() -> T,
) -> Result<Result<T, Box<Diagnostic>>, CommandError> {
    let locked = output.holds_run_lock();
    let (lock, held) = match lock_and_take(ports, holder, (root, locked), configuration)? {
        Ok(taken) => taken,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    if let Some(lock) = lock {
        output.keep_zone(lock.hand_over());
    }
    let renewed = held
        .as_ref()
        .map(mergus_publish::PointerLease::renew_before_move);
    let gold = gold_of(configuration);
    if let (Some(held), Some(gold)) = (held, gold) {
        output.keep_lease((root.to_path_buf(), gold), held.detach());
    }
    if let Some(Err(error)) = renewed {
        return Ok(Err(Box::new(diagnostic(&error)?)));
    }
    Ok(Ok(action()))
}

#[cfg(test)]
mod tests {
    use mergus_ports::Message;
    #[test]
    fn mg_req_0734_a_failed_removal_warns_with_its_own_code() {
        let error = mergus_publish::LeaseError::Catalog(mergus_catalog::CatalogError::Port {
            key: "/gold/catalog/envs/prod/.lease".to_owned(),
            source: mergus_ports::PortError::Failed(Message::said("disk gone")),
        });
        let warning = super::removal(&error);
        assert!(warning.warning);
        assert_eq!(warning.code, "MG-1303");
        assert_ne!(warning.code, mergus_publish::LEASE_LOST);
    }
}
