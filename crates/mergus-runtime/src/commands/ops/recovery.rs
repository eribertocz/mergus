//! What a command that writes a journal does with the ops directory before its journal
//! exists: its settings, and the journals other runs left (MG-REQ-1102.4, MG-REQ-1104.1).

use std::path::Path;

use mergus_ops::{OpsSettings, recover};
use mergus_ports::{Database, FileSystem, Timestamp};
use serde_json::Value;

use super::{shown, warning};
use crate::commands::diagnostic::Diagnostic;
use crate::commands::ports::Ports;

/// The ops settings of the project at `root`; a project whose configuration is not valid gets
/// no retention (MG-REQ-1104.1).
pub fn settings(ports: &Ports<'_>, root: &Path) -> OpsSettings {
    let project = project_toml(ports, root);
    let settings = OpsSettings::of_project(root, project.as_ref());
    if mergus_project::read_configuration(ports.files, root).is_err() {
        return settings.without_retention();
    }
    settings
}

/// `project.toml` of the project at `root` as JSON, or `None` when it cannot be read.
pub(super) fn project_toml(ports: &Ports<'_>, root: &Path) -> Option<Value> {
    ports
        .files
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
            .map(|(path, error)| {
                warning(format!("the journal `{}` was kept: {error}", shown(path)))
            })
            .collect(),
        Err(error) => vec![warning(format!(
            "the journals of `{}` were kept: {error}",
            shown(&settings.journals())
        ))],
    }
}
