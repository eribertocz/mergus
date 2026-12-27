//! What a command that writes a journal does with the ops directory before its journal
//! exists: its settings, its lock, and the journals other runs left (MG-REQ-1102.4, MG-REQ-1104.1).

use std::path::Path;

use mergus_ops::{JournalLock, OpsError, OpsSettings, recover};
use mergus_ports::{Database, FileSystem, PortError, Timestamp, message};
use serde_json::Value;

use super::{shown, warning};
use crate::commands::ports::Ports;
use mergus_contracts::{Diagnostic, text};

/// The ops settings of the project at `root`; a project whose configuration is not valid gets
/// no retention (MG-REQ-1104.1).
pub(crate) fn settings(ports: &Ports<'_>, root: &Path) -> OpsSettings {
    settings_of(ports.files, root)
}

/// The same, read with `files`.
pub(crate) fn settings_of(files: &dyn FileSystem, root: &Path) -> OpsSettings {
    let project = project_toml(files, root);
    let settings = OpsSettings::of_project(root, project.as_ref());
    if mergus_project::read_configuration(files, root).is_err() {
        return settings.without_retention();
    }
    settings
}

/// `project.toml` of the project at `root` as JSON, or `None` when it cannot be read.
pub(super) fn project_toml(files: &dyn FileSystem, root: &Path) -> Option<Value> {
    files
        .read(&root.join("project.toml"))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| mergus_project::toml_to_json("project.toml", &text).ok())
}

/// Loads the journals other runs left, at `now`; the warning `MG-1101` of each one kept
/// (MG-REQ-0277.1).
pub(super) fn recovered(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
    now: Timestamp,
) -> Vec<Diagnostic> {
    match recover(database, files, settings, run_id, now) {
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

/// The warning `MG-1101` of a journal the ops directory cannot hold (MG-REQ-1102.5).
pub(super) fn not_created(settings: &OpsSettings, error: &OpsError) -> Diagnostic {
    warning(text!(
        "runtime-no-journal",
        path = shown(&settings.dir),
        error
    ))
}

#[cfg(test)]
mod tests {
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
        let settings = OpsSettings::of_project(Path::new("/work/sales"), None);
        let told = |files: &SimFileSystem| {
            let now = Timestamp::from_unix_nanos(0);
            recovered(&Closed, files, &settings, "own", now)
        };
        // Without a journal nothing is loaded.
        assert_eq!(told(&files).len(), 0);
        files.create_dir_all(&settings.journals()).unwrap();
        files.write(&settings.journal("other"), b"").unwrap();
        let warnings = told(&files);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "MG-1101");
    }
}
