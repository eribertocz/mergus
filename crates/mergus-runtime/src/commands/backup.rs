//! `mergus backup verify <directory>`: checks a copy of the durable places of a project made
//! while Mergus was stopped, and changes nothing (MG-REQ-1551).
//!
//! The copy holds one directory per place, named `project`, `raw`, `gold` and `ops`
//! (MG-REQ-1550). [`copy`] reads the copy's `project.toml` with each location replaced by its
//! directory in the copy, so that every check reads the copy; [`tables`] reads the tables the
//! current manifests pin.

mod copy;
mod tables;

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogError, CatalogStore, STATE_VERSION, check_version, read_marker};
use mergus_ops::OpsSettings;
use mergus_ops::migrations::compare;
use mergus_ops::ops_version;
use mergus_ops::tables::CONTRACT_VERSION;
use mergus_ports::Environment;
use mergus_project::{ConfigFile, Configuration, Parameters, toml_to_json};

use crate::commands::args::Invocation;
use crate::commands::audit::{audit_findings, manifest_findings};
use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project::plain;
use crate::commands::table::DIRECTORY;
use crate::commands::validate::{source_line, stage_1};
use copy::{Copy, PROJECT, missing};

/// The configuration file of the copied project.
const PROJECT_TOML: &str = "project.toml";

/// Checks the copy in the directory `invocation` names and returns every finding of one pass
/// (MG-REQ-1551.3). With none, it says so.
///
/// # Errors
///
/// Fails when the current directory or the copied project cannot be read, or the system's
/// temporary directory cannot be written.
pub fn verify(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let directory = directory_of(ports.environment, invocation)?;
    let root = directory.join(PROJECT);
    let manifest = root.join(PROJECT_TOML);
    let found = ports
        .files
        .exists(&manifest)
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    if !found {
        // Which other places the copy needs is written in that file.
        return Ok(vec![missing(
            PROJECT,
            &format!("`{}` does not exist", manifest.display()),
        )]);
    }
    let scratch = temporary(ports.environment).join(format!("mergus-verify-{}", output.run_id()));
    ports
        .files
        .create_private_dir(&scratch)
        .map_err(|error| CliError::Unwritable {
            path: scratch.display().to_string(),
            message: error.to_string(),
        })?;
    let checked = check(ports, &directory, &root, &scratch);
    let emptied = ports.files.remove_dir_all(&scratch);
    let mut diagnostics = checked?;
    emptied.map_err(|error| CliError::Unwritable {
        path: scratch.display().to_string(),
        message: error.to_string(),
    })?;
    for diagnostic in &mut diagnostics {
        diagnostic.source = source_line(ports.files, &root, diagnostic);
    }
    if diagnostics.iter().all(|found| found.warning) {
        output.report(&format!(
            "The copy in {} is complete and can be read.\n",
            directory.display()
        ))?;
    }
    Ok(diagnostics)
}

/// The directory of the copied project of `invocation`, for the cache it sets
/// (MG-REQ-1551.7).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the current directory cannot be read.
pub fn project_of(
    environment: &dyn Environment,
    invocation: &Invocation,
) -> Result<PathBuf, CliError> {
    directory_of(environment, invocation).map(|directory| directory.join(PROJECT))
}

/// The system's temporary directory.
fn temporary(environment: &dyn Environment) -> PathBuf {
    let (names, default): (&[&str], &str) = if cfg!(windows) {
        (&["TMP", "TEMP"], r"C:\Windows\Temp")
    } else {
        (&["TMPDIR"], "/tmp")
    };
    names
        .iter()
        .find_map(|name| environment.var(name).filter(|value| !value.is_empty()))
        .map_or_else(|| PathBuf::from(default), PathBuf::from)
}

/// The directory `invocation` names, from the current one.
fn directory_of(
    environment: &dyn Environment,
    invocation: &Invocation,
) -> Result<PathBuf, CliError> {
    let given = Path::new(invocation.value(DIRECTORY).unwrap_or_default());
    if given.is_absolute() {
        return Ok(plain(given));
    }
    environment
        .current_dir()
        .map(|current| plain(&current.join(given)))
        .map_err(|error| CliError::Unreadable(error.to_string()))
}

/// Every finding of the copy in `directory`, whose project is at `root`; what DuckDB opens is
/// copied to `scratch` first.
fn check(
    ports: &Ports<'_>,
    directory: &Path,
    root: &Path,
    scratch: &Path,
) -> Result<Vec<Diagnostic>, CliError> {
    let mut diagnostics = Vec::new();
    let (_, configuration) = stage_1(ports, root, &mut diagnostics)?;
    // What stage 1 refuses hides no other finding, as long as the file is TOML.
    let Some(configuration) = configuration.or_else(|| written(ports, root)) else {
        return Ok(diagnostics);
    };
    let copy = Copy::of(ports.files, directory, &configuration)?;
    diagnostics.extend(copy.missing);
    let configuration = copy.configuration;
    let settings = OpsSettings::of_project(root, Some(&configuration.project.value));
    diagnostics.extend(newer_state(ports, root, &settings, scratch)?);
    if let Err(error) = audit_findings(ports, directory, &settings.audit(), &mut diagnostics) {
        diagnostics.push(Diagnostic::of_cli(&error));
    }
    let mut stores = Vec::new();
    for environment in configuration.environments() {
        let Some(gold) = copy.golds.get(&environment) else {
            continue;
        };
        if !stores.contains(gold) {
            diagnostics.extend(newer_catalog(ports, gold));
            stores.push(gold.clone());
        }
        let Ok(seen) = configuration.for_environment(&environment) else {
            continue;
        };
        match manifest_findings(ports.files, root, &seen, &environment) {
            Ok((_, broken)) => diagnostics.extend(broken),
            Err(error) => diagnostics.push(Diagnostic::of_cli(&error)),
        }
        diagnostics.extend(pinned(ports, root, &seen, &environment, scratch));
    }
    Ok(diagnostics)
}

/// The configuration of the project at `root` as its `project.toml` writes it, unchecked and
/// with no source; `None` when the file is not TOML.
fn written(ports: &Ports<'_>, root: &Path) -> Option<Configuration> {
    let text = String::from_utf8(ports.files.read(&root.join(PROJECT_TOML)).ok()?).ok()?;
    let value = toml_to_json(PROJECT_TOML, &text).ok()?;
    let project = ConfigFile {
        path: PROJECT_TOML.to_owned(),
        canonical: String::new(),
        value,
    };
    Some(Configuration {
        project,
        sources: Vec::new(),
        parameters: Parameters::default(),
    })
}

/// The findings of the tables the current manifest of `environment` pins; a manifest that
/// cannot be read is one.
fn pinned(
    ports: &Ports<'_>,
    root: &Path,
    seen: &Configuration,
    environment: &str,
    scratch: &Path,
) -> Vec<Diagnostic> {
    match crate::current_manifest(ports.files, root, seen, environment) {
        Ok(Some(manifest)) => tables::unreadable(ports, seen, &manifest, scratch),
        // The walk of the chain reports a manifest that is missing or cannot be read.
        Ok(None) | Err(_) => Vec::new(),
    }
}

/// The error of `.mergus/` and of the ops database when they are of a version newer than the
/// binary (MG-REQ-1541.3). The database is opened from a copy in `scratch`: opening a DuckDB
/// file may write to it.
fn newer_state(
    ports: &Ports<'_>,
    root: &Path,
    settings: &OpsSettings,
    scratch: &Path,
) -> Result<Vec<Diagnostic>, CliError> {
    let mut found = Vec::new();
    let state = root.join(".mergus");
    let marker = read_marker(ports.files, &state).and_then(|version| match version {
        Some(version) => check_version(&state.display().to_string(), version),
        None => Ok(()),
    });
    found.extend(marker.err().and_then(|error| newer(&error)));
    let database = settings.database();
    let exists = ports
        .files
        .exists(&database)
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    let Some(duckdb) = ports.ops_database.filter(|_| exists) else {
        return Ok(found);
    };
    let ops = scratch.join("ops");
    let opened = tables::duplicate(ports.files, &database, &ops)
        .map_err(|error| error.to_string())
        .and_then(|_| {
            let copied = serde_json::json!({
                "ops": { "profile": "local", "location": ops.display().to_string() }
            });
            let settings = OpsSettings::of_project(root, Some(&copied));
            ops_version(duckdb, ports.files, &settings).map_err(|error| error.to_string())
        });
    match opened {
        Ok(Some(version)) if compare(&version, CONTRACT_VERSION) == Some(Ordering::Greater) => {
            found.push(Diagnostic::of_cli(&CliError::NewerState {
                path: database.display().to_string(),
                found: format!("mergus_ops {version}"),
                binary: format!("mergus_ops {CONTRACT_VERSION}"),
            }));
        }
        Ok(_) => {}
        Err(message) => found.push(Diagnostic::of_cli(&CliError::Unreadable(message))),
    }
    Ok(found)
}

/// The error of the catalog root `gold` when it is of a version newer than the binary.
fn newer_catalog(ports: &Ports<'_>, gold: &Path) -> Option<Diagnostic> {
    let store = CatalogStore::local(ports.files, gold);
    store.check_state().err().and_then(|error| newer(&error))
}

/// The diagnostic of a state version this binary cannot read; `None` for an older one, which
/// it can migrate (MG-REQ-1541.2).
fn newer(error: &CatalogError) -> Option<Diagnostic> {
    let error = match error {
        CatalogError::StateVersion { found, .. } if *found < STATE_VERSION => return None,
        CatalogError::StateVersion { key, found, binary } => CliError::NewerState {
            path: key.clone(),
            found: format!("state version {found}"),
            binary: format!("state version {binary}"),
        },
        error => CliError::Unreadable(error.to_string()),
    };
    Some(Diagnostic::of_cli(&error))
}
