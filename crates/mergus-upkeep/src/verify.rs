//! The check of a copy of the durable places of a project made while Mergus was stopped, which
//! changes nothing (MG-REQ-1551).
//!
//! The copy holds the folder of the project as `project`, and each place that it has elsewhere as
//! `warehouse`, `data` or `files` (MG-REQ-1550). [`Copy`] replaces each place of the configuration
//! by its directory in the copy, so that every check reads the copy; [`tables`] reads the tables the current manifests
//! pin.

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_contracts::{Diagnostic, Told};
use mergus_ops::{OpsPlace, OpsSettings, audit_log};
use mergus_ports::{DatabaseLocation, Extension};
use mergus_project::{Configuration, is_dev};

use crate::copy::Copy;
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
/// Fails when the file system cannot tell whether a place or operations is there.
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
        missing: mut findings,
    } = Copy::of(ports.files, directory, configuration)?;
    findings.extend(audit(ports, root, scratch)?);
    let mut stores = Vec::new();
    for environment in configuration.environments() {
        let Ok(seen) = configuration.for_environment(&environment) else {
            continue;
        };
        // The store of one person is in no copy (MG-REQ-0540.3).
        let warehouse = seen.warehouse(root);
        if is_dev(&environment) || warehouse.in_object_store() {
            continue;
        }
        if !stores.contains(&warehouse.published) {
            let state = CatalogStore::local(ports.files, &warehouse.published).check_state();
            findings.extend(state.err().map(|error| (&UpkeepError::from(&error)).into()));
            stores.push(warehouse.published.clone());
        }
        findings.extend(broken(environment_chain(
            ports.files,
            root,
            &seen,
            &environment,
        )));
        // A place that the copy lacks is reported once, not for each of its tables.
        if !ports.files.exists(&warehouse.location).unwrap_or(true) {
            continue;
        }
        // The walk of the chain reports a manifest that is missing or cannot be read.
        if let Ok(Some(manifest)) =
            mergus_publish::current_manifest(ports.files, root, &seen, &environment)
        {
            findings.extend(tables::unreadable(ports, &warehouse, &manifest, scratch));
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

/// The findings of the audit log of the operations of the project at `root`, read from a copy of
/// their file in `scratch`; an operations that cannot be read is one.
fn audit(
    ports: UpkeepPorts<'_>,
    root: &Path,
    scratch: &Path,
) -> Result<Vec<Diagnostic>, UpkeepError> {
    let place = OpsPlace::in_project(root);
    let (Some(database), Some(file)) = (ports.ops_database, place.file()) else {
        return Ok(Vec::new());
    };
    let exists = ports
        .files
        .exists(file)
        .map_err(|error| UpkeepError::Unreadable(error.text()))?;
    if !exists {
        return Ok(Vec::new());
    }
    // Without the extension in the cache, the log cannot be read (MG-REQ-1551.7).
    let loaded = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(|error| UpkeepError::Unreadable(error.text()))
        .map(|mut connection| tables::load_cached(connection.as_mut(), Extension::Sqlite))?;
    if let Err(unread) = loaded {
        let hint = unread.hint();
        let found: Diagnostic = (&UpkeepError::Unreadable(unread.reason)).into();
        return Ok(vec![Diagnostic {
            hint: hint.or(found.hint),
            ..found
        }]);
    }
    let copied = scratch.join("operations");
    let log = tables::duplicate(ports.files, file, &copied)
        .map_err(|error| error.text())
        .and_then(|copy| {
            let settings = OpsSettings::new(OpsPlace::Sqlite(copy), copied, None);
            audit_log(database, ports.files, &settings).map_err(|error| error.text())
        });
    Ok(match log {
        Ok(log) => audit_chain(&log, root, &place).1,
        Err(message) => vec![(&UpkeepError::Unreadable(message)).into()],
    })
}
