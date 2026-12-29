//! What a command that writes a journal does with operations and its work folder before its journal
//! exists: its settings, its lock, and the journals other runs left (MG-REQ-1102.4, MG-REQ-1104.1).

use std::path::Path;
use std::sync::Arc;

use mergus_ops::{JournalLock, OpsError, OpsPlace, OpsSettings, recover};
use mergus_ports::{Clock, Database, FileSystem, PortError, message};
use mergus_project::{SecretForm, catalog_of};
use mergus_security::{Reference, SecretPlaces};
use serde_json::Value;

use super::{shown, warning};
use crate::commands::error::CommandError;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Told, text};

/// The operations of the project at `root`, of the kind of the catalog of its store, for every
/// environment (MG-REQ-0536.1), with its work folder. A project whose configuration is not valid
/// gets no retention (MG-REQ-1104.1).
///
/// # Errors
///
/// Fails with [`CycleError::NoDatabase`] when the user has no cache directory for the work folder.
pub(crate) fn settings(ports: &crate::Ports<'_>, root: &Path) -> Result<OpsSettings, CommandError> {
    let project = project_toml(ports.files, root);
    let settings = settings_of(ports, root, project.as_ref())?;
    if mergus_project::read_configuration(ports.files, root).is_err() {
        return Ok(settings.without_retention());
    }
    Ok(settings)
}

/// The operations of the project at `root` whose `project.toml` is `project`.
///
/// # Errors
///
/// Fails as [`settings`] does.
pub(crate) fn settings_of(
    ports: &crate::Ports<'_>,
    root: &Path,
    project: Option<&Value>,
) -> Result<OpsSettings, CommandError> {
    let work = project::work_of(ports.environment, ports.files, root)?;
    Ok(OpsSettings::new(place(ports, root, project), work, project))
}

/// Where the operations of the project at `root`, whose `project.toml` is `project`, are kept.
fn place(ports: &crate::Ports<'_>, root: &Path, project: Option<&Value>) -> OpsPlace {
    let catalog = project.and_then(catalog_of);
    let Some(form) = catalog.and_then(SecretForm::of_value) else {
        return OpsPlace::in_project(root);
    };
    let name = form.text();
    let Some(reference) = Reference::parse(&name) else {
        return OpsPlace::in_project(root);
    };
    let places = SecretPlaces {
        environment: ports.environment,
        keychain: ports.keychain,
        files: ports.files,
        root,
        witness: ports.witness,
    };
    match places.resolve(&reference, "warehouse.catalog") {
        Ok(connection) => OpsPlace::Postgres {
            connection: Arc::new(connection),
            name,
        },
        Err(error) => OpsPlace::Unknown {
            name,
            reason: error.text(),
        },
    }
}

/// `project.toml` of the project at `root` as JSON, or `None` when it cannot be read.
pub(super) fn project_toml(files: &dyn FileSystem, root: &Path) -> Option<Value> {
    files
        .read(&root.join("code/project.toml"))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| mergus_project::toml_to_json("code/project.toml", &text).ok())
}

/// Loads the journals other runs left; the warning `MG-1101` of each one kept
/// (MG-REQ-0277.1).
pub(super) fn recovered(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
    clock: &dyn Clock,
) -> Vec<Diagnostic> {
    match recover(database, files, settings, run_id, clock) {
        Ok(recovery) => recovery
            .kept
            .iter()
            .map(|(path, error)| warning(text!("runtime-journal-kept", path = shown(path), error)))
            .collect(),
        Err(error) => vec![warning(text!(
            "runtime-journals-kept",
            path = shown(&settings.journals()),
            error = &error
        ))],
    }
}

/// Takes the lock of the journal of `run_id` (MG-REQ-1102.6); `None`, with the warning of a
/// journal that cannot be created, when it cannot be taken (MG-REQ-1102.5).
pub(super) fn take_lock(
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Option<JournalLock> {
    let error = match JournalLock::take(files, settings, run_id) {
        Ok(Some(lock)) => return Some(lock),
        Ok(None) => OpsError::File {
            path: shown(&settings.journal_lock(run_id)),
            source: PortError::Failed(message!("runtime-held")),
        },
        Err(error) => error,
    };
    warnings.push(not_created(settings, &error));
    None
}

/// The warning `MG-1101` of a journal the work folder cannot hold (MG-REQ-1102.5).
pub(super) fn not_created(settings: &OpsSettings, error: &OpsError) -> Diagnostic {
    warning(text!(
        "runtime-no-journal",
        path = shown(&settings.journals()),
        error
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mergus_ports::real::RealClock;
    use mergus_ports::{DatabaseConnection, DatabaseLocation};
    use mergus_sim::SimFileSystem;

    use super::*;

    /// A database that cannot be opened.
    struct Closed;

    impl Database for Closed {
        fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
            Err(PortError::Failed(message!("runtime-held")))
        }
    }

    #[test]
    fn mg_req_0277_1_the_journals_that_cannot_be_loaded_are_told() {
        let files = SimFileSystem::new();
        let settings = OpsSettings::new(
            OpsPlace::in_project(Path::new("/work/sales")),
            PathBuf::from("/cache/work/sales"),
            None,
        );
        let clock = RealClock::new();
        let told = |files: &SimFileSystem| recovered(&Closed, files, &settings, "own", &clock);
        // Without a journal nothing is loaded.
        assert_eq!(told(&files).len(), 0);
        files.create_dir_all(&settings.journals()).unwrap();
        files.write(&settings.journal("other"), b"").unwrap();
        let warnings = told(&files);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "MG-1101");
    }
}
