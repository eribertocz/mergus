//! The check of a copy of the durable places of a project made while Mergus was stopped, which
//! changes nothing (MG-REQ-1551).
//!
//! The copy holds one directory per place, named `project`, `raw`, `gold` and `ops`
//! (MG-REQ-1550). [`Copy`] replaces each location of the configuration by its directory in the
//! copy, so that every check reads the copy; [`tables`] reads the tables the current manifests
//! pin.

use std::path::Path;

use mergus_catalog::{CatalogStore, read_marker};
use mergus_contracts::{Diagnostic, Told};
use mergus_ops::{OpsSettings, ops_state};
use mergus_project::Configuration;

use crate::copy::Copy;
use crate::state::of_binary;
use crate::{UpkeepError, UpkeepPorts, audit_chain, environment_chain, tables};

/// A copy to verify.
#[derive(Clone, Copy, Debug)]
pub struct CopyToVerify<'a> {
    /// The directory of the copy.
    pub directory: &'a Path,
    /// The configuration of the copied project.
    pub configuration: &'a Configuration,
    /// An empty directory, where what DuckDB opens is copied first: opening a file may write
    /// to it.
    pub scratch: &'a Path,
}

/// Every finding of `copy` beside those of its project files: the places it lacks, state of
/// another version than the binary, broken hash chains, and tables that cannot be read
/// (MG-REQ-1551.3).
///
/// # Errors
///
/// Fails when the file system cannot tell whether a place or the ops database is there.
pub fn verify(
    ports: UpkeepPorts<'_>,
    copy: CopyToVerify<'_>,
) -> Result<Vec<Diagnostic>, UpkeepError> {
    let CopyToVerify {
        directory,
        configuration,
        scratch,
    } = copy;
    let root = &directory.join(crate::PROJECT);
    let Copy {
        configuration,
        golds,
        missing: mut findings,
    } = Copy::of(ports.files, directory, configuration)?;
    let settings = OpsSettings::of_project(root, Some(&configuration.project.value));
    findings.extend(other_state(ports, root, &settings, scratch)?);
    findings.extend(broken(audit_chain(
        ports.files,
        directory,
        &settings.audit(),
    )));
    let mut stores = Vec::new();
    for environment in configuration.environments() {
        let Some(gold) = golds.get(&environment) else {
            continue;
        };
        if !stores.contains(gold) {
            let state = CatalogStore::local(ports.files, gold).check_state();
            findings.extend(state.err().map(|error| (&UpkeepError::from(&error)).into()));
            stores.push(gold.clone());
        }
        let Ok(seen) = configuration.for_environment(&environment) else {
            continue;
        };
        findings.extend(broken(environment_chain(
            ports.files,
            root,
            &seen,
            &environment,
        )));
        // The walk of the chain reports a manifest that is missing or cannot be read.
        if let Ok(Some(manifest)) =
            mergus_publish::current_manifest(ports.files, root, &seen, &environment)
        {
            findings.extend(tables::unreadable(ports, &seen, &manifest, scratch));
        }
    }
    Ok(findings)
}

/// The findings of a chain; a chain that cannot be read is one.
fn broken(chain: Result<(usize, Vec<Diagnostic>), UpkeepError>) -> Vec<Diagnostic> {
    match chain {
        Ok((_, broken)) => broken,
        Err(error) => vec![(&error).into()],
    }
}

/// The finding of `.mergus/` and of the ops database when they are of another state version than
/// the binary (MG-REQ-1541). The database is opened from a copy in `scratch`.
fn other_state(
    ports: UpkeepPorts<'_>,
    root: &Path,
    settings: &OpsSettings,
    scratch: &Path,
) -> Result<Vec<Diagnostic>, UpkeepError> {
    let mut found = Vec::new();
    let state = root.join(".mergus");
    let marker = read_marker(ports.files, &state)
        .map_err(|error| UpkeepError::from(&error))
        .and_then(|version| version.map_or(Ok(()), |version| of_binary(&state, version)));
    found.extend(marker.err().map(|error| Diagnostic::from(&error)));
    let database = settings.database();
    let exists = ports
        .files
        .exists(&database)
        .map_err(|error| UpkeepError::Unreadable(error.text()))?;
    let Some(duckdb) = ports.ops_database.filter(|_| exists) else {
        return Ok(found);
    };
    let ops = scratch.join("ops");
    let opened = tables::duplicate(ports.files, &database, &ops)
        .map_err(|error| error.text())
        .and_then(|_| {
            let copied = serde_json::json!({
                "ops": { "profile": "local", "location": ops.display().to_string() }
            });
            let settings = OpsSettings::of_project(root, Some(&copied));
            ops_state(duckdb, ports.files, &settings).map_err(|error| error.text())
        });
    let error = match opened {
        Ok(version) => version.and_then(|found| of_binary(&database, found).err()),
        Err(message) => Some(UpkeepError::Unreadable(message)),
    };
    found.extend(error.as_ref().map(Diagnostic::from));
    Ok(found)
}
