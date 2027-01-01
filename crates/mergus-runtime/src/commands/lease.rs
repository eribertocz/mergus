//! The publisher lease of a command that moves a pointer (MG-REQ-0734): taken after its run
//! lock and before it changes anything, renewed while it works, removed by its finalizer.

use std::path::Path;
use std::sync::Arc;

use mergus_cycle::{RunError, RunLock, SharedLock, ended, shared_lock, shared_store};
use mergus_load::{open_store, store_of};
use mergus_ports::real::RealClock;
use mergus_project::{Catalog, Configuration, Warehouse};
use mergus_publish::{
    Ending, Held, LeaseError, PointerLease as _, Taker, acquire, finish_left, published_in,
    say_lease,
};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::moving;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Told, text};

/// The code of a store that failed, when the failure has none of its own.
const STORE_FAILED: &str = "MG-0506";

/// The lease the command `invocation` of the run `run_id` takes on the environment of `ports`,
/// beside the pointer of `warehouse`, the store of the project at `root` (MG-REQ-0734.1), or the
/// `MG-0713` diagnostic of a live lease of another command (MG-REQ-0734.5).
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn take<'a>(
    ports: &'a Ports<'_>,
    invocation: &Invocation,
    root: &Path,
    warehouse: &Warehouse,
    run_id: &str,
) -> Result<Result<Taken<'a>, Box<Diagnostic>>, CommandError> {
    let command = invocation.command.name();
    take_on(ports, (command, ports.env, run_id), root, warehouse)
}

/// The lease of a command, and the lock of its run where another computer sees it, when the store
/// is in PostgreSQL (MG-REQ-0540.4).
pub(crate) type Taken<'a> = (Held<'a>, Option<SharedLock>);

/// The run lock of a command, `None` when it holds it already, and its lease.
pub(crate) type Locked<'a> = (Option<RunLock<'a>>, Taken<'a>);

/// The run lock and the lease of `command`, run `run_id`, which moves the pointer of
/// `environment` in `warehouse` (MG-REQ-0734.1): `promote` and `rollback` take the run lock of
/// MG-REQ-0503.3 first, then the lease. A command that ran a run already, as `promote` that runs
/// its source again, holds the lock of that run until its finalizer (`locked`). Or the diagnostic
/// of a lock or lease another command holds.
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the lease cannot be read or written.
pub(crate) fn lock_and_take<'a>(
    ports: &'a Ports<'_>,
    (command, environment, run_id): (&str, &str, &str),
    (root, locked): (&Path, bool),
    warehouse: &Warehouse,
) -> Result<Result<Locked<'a>, Box<Diagnostic>>, CommandError> {
    let lock = if locked {
        None
    } else {
        let work = project::work_of(ports.environment, ports.files, root)?;
        match RunLock::take(ports.files, &work, run_id) {
            Ok(lock) => Some(lock),
            Err(error) => return unlocked(&error).map(Err),
        }
    };
    let held = take_on(ports, (command, environment, run_id), root, warehouse)?;
    Ok(held.map(|held| (lock, held)))
}

/// Why the work zone of a command cannot be written.
fn unlocked(error: &RunError) -> Result<Box<Diagnostic>, CommandError> {
    let code = error.code();
    let code = code.ok_or_else(|| CommandError::Internal(error.text()))?;
    Ok(Box::new(Diagnostic::of_code(code, error.text())))
}

fn take_on<'a>(
    ports: &'a Ports<'_>,
    (command, environment, run_id): (&str, &str, &str),
    root: &Path,
    warehouse: &Warehouse,
) -> Result<Result<Taken<'a>, Box<Diagnostic>>, CommandError> {
    let taker = Taker {
        run_id: run_id.to_owned(),
        command: command.to_owned(),
        host: ports.environment.host_name().unwrap_or_default(),
        project: root.to_path_buf(),
        work: project::work_of(ports.environment, ports.files, root)?,
        pid: ports.spawner.own_id(),
    };
    let shared = shared_store(&ports.cycle(), root, warehouse)
        .map_err(|error| CommandError::Unreadable(error.text()))?
        .zip(ports.database);
    let lock = shared
        .as_ref()
        .map(|(store, database)| shared_lock(*database, store, run_id));
    let lock = match lock.transpose() {
        Ok(lock) => lock.flatten(),
        Err(error) => {
            let code = error.code().unwrap_or(STORE_FAILED);
            return Ok(Err(Box::new(Diagnostic::of_code(code, error.text()))));
        }
    };
    let ended =
        |run: &str| matches!(&shared, Some((store, database)) if ended(*database, store, run));
    let catalog = published_in(ports.files, warehouse);
    // MG-REQ-0734.4: said before the lease is written, so that a stop at any point leaves its proof.
    if let Some(file) = catalog.lease_file(environment)
        && let Err((file, error)) = say_lease(ports.files, &taker.work, run_id, &file)
    {
        let (path, message) = (file.display().to_string(), error.text());
        return unlocked(&RunError::Scratch { path, message }).map(Err);
    }
    let looked = (ports.files, &ended as &dyn Fn(&str) -> bool);
    match acquire(catalog, looked, ports.clock, environment, taker) {
        Ok(held) => Ok(Ok((held, lock))),
        Err(error) => diagnostic(&error).map(|diagnostic| Err(Box::new(diagnostic))),
    }
}

/// Ends the publication that a stopped command left in the store of the project at `root` for
/// `environment`, once its lease is `held` and before anything is planned or changed
/// (MG-REQ-0906.4), and says so on `output`; why it cannot, if it cannot.
///
/// # Errors
///
/// Fails when the output cannot be written.
pub(crate) fn end_left(
    ports: &Ports<'_>,
    (root, configuration): (&Path, &Configuration),
    environment: &str,
    held: &Held<'_>,
    output: &mut Output<'_>,
) -> Result<Result<(), Box<Diagnostic>>, CommandError> {
    let (cycle, warehouse) = (ports.cycle(), configuration.warehouse(root));
    let store = store_of(configuration, root, &cycle.catalog_secrets(), ports.files);
    // A store whose secret has no value is not opened: what uses it says why.
    let (Some(database), Ok(store)) = (ports.database, store) else {
        return Ok(Ok(()));
    };
    if let Catalog::Sqlite { file } = &warehouse.catalog
        && !ports.files.exists(file).unwrap_or(true)
    {
        return Ok(Ok(()));
    }
    let failed = |code, text| Ok(Err(Box::new(Diagnostic::of_code(code, text))));
    let opened = open_store(database, ports.files, &store, Arc::new(RealClock::new()));
    let mut store = match opened {
        Ok(store) => store,
        // As the loads of the run say it, which would open it next.
        Err(error) => {
            return failed(error.code().unwrap_or(STORE_FAILED), error.text());
        }
    };
    let ending = Ending {
        catalog: &published_in(ports.files, &warehouse),
        environment,
        location: &warehouse.location.display().to_string(),
        clock: ports.clock,
        lease: Some(held),
    };
    match finish_left(&ending, &mut store) {
        Ok(None) => Ok(Ok(())),
        Ok(Some(manifest)) => {
            let ended = text!(
                "runtime-publication-ended",
                manifest = manifest.as_str(),
                environment
            );
            output.progress(&ended)?;
            Ok(Ok(()))
        }
        Err(error) => failed(error.code(), error.text()),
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
        Some(code) => Diagnostic::of_code(code, error.text()),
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
        .map(|code| Diagnostic::of_code(code, error.text()))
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
    let warehouse = configuration.warehouse(root);
    let (lock, (held, shared)) = match lock_and_take(ports, holder, (root, locked), &warehouse)? {
        Ok(taken) => taken,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    if let Some(lock) = lock {
        output.keep_zone(lock.hand_over());
    }
    if let Some(moved) = moving::moved_meanwhile(ports, root, configuration)? {
        output.keep_lease(warehouse, (held.detach(), shared));
        return Ok(Err(Box::new(moved)));
    }
    if let Err(left) = end_left(ports, (root, configuration), holder.1, &held, output)? {
        output.keep_lease(warehouse, (held.detach(), shared));
        return Ok(Err(left));
    }
    let renewed = held.renew_before_move();
    output.keep_lease(warehouse, (held.detach(), shared));
    if let Err(error) = renewed {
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
