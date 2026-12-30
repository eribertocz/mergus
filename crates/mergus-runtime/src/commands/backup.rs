//! `mergus backup verify <directory>`: checks a copy of the durable places of a project made
//! while Mergus was stopped, and changes nothing (MG-REQ-1551).
//!
//! The copy holds the folder of the project as `project`, and each place that it has elsewhere as
//! `warehouse`, `data` or `files` (MG-REQ-1550). [`mergus_upkeep::verify`] checks everything but the files of the project.

use std::path::{Path, PathBuf};

use mergus_ports::Environment;
use mergus_project::plain;
use mergus_project::{ConfigFile, Configuration, Parameters, toml_to_json};
use mergus_upkeep::{CopyToVerify, PROJECT};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::table::DIRECTORY;
use crate::commands::validate::{source_line, stage_1};
use mergus_contracts::Diagnostic;

/// The configuration file of the copied project.
const PROJECT_TOML: &str = "code/project.toml";

/// Checks the copy in the directory `invocation` names and returns every finding of one pass
/// (MG-REQ-1551.3). With none, it says so.
///
/// # Errors
///
/// Fails when the current directory or the copied project cannot be read, or the system's
/// temporary directory cannot be written.
pub(crate) fn verify(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let directory = directory_of(ports.environment, invocation)?;
    let root = directory.join(PROJECT);
    let manifest = root.join(PROJECT_TOML);
    let found = ports
        .files
        .exists(&manifest)
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    if !found {
        // Which other places the copy needs is written in that file.
        return Ok(vec![mergus_upkeep::missing_project(&manifest)]);
    }
    let scratch = temporary(ports.environment).join(format!("mergus-verify-{}", output.run_id()));
    ports
        .files
        .create_private_dir(&scratch)
        .map_err(|error| CommandError::Unwritable {
            path: scratch.display().to_string(),
            message: error.text(),
        })?;
    let checked = check(ports, &directory, &root, &scratch);
    let emptied = ports.files.remove_dir_all(&scratch);
    let mut diagnostics = checked?;
    emptied.map_err(|error| CommandError::Unwritable {
        path: scratch.display().to_string(),
        message: error.text(),
    })?;
    for diagnostic in &mut diagnostics {
        diagnostic.source = source_line(ports.files, &root, diagnostic);
    }
    if diagnostics.iter().all(|found| found.warning) {
        output.outcome(Outcome::BackupWhole { directory })?;
    }
    Ok(diagnostics)
}

/// The directory of the copied project of `invocation`, for the cache it sets
/// (MG-REQ-1551.7).
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the current directory cannot be read.
pub(crate) fn project_of(
    environment: &dyn Environment,
    invocation: &Invocation,
) -> Result<PathBuf, CommandError> {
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
) -> Result<PathBuf, CommandError> {
    let given = Path::new(invocation.value(DIRECTORY).unwrap_or_default());
    if given.is_absolute() {
        return Ok(plain(given));
    }
    environment
        .current_dir()
        .map(|current| plain(&current.join(given)))
        .map_err(|error| CommandError::Unreadable(error.text()))
}

/// Every finding of the copy in `directory`, whose project is at `root`; what DuckDB opens is
/// copied to `scratch` first.
fn check(
    ports: &Ports<'_>,
    directory: &Path,
    root: &Path,
    scratch: &Path,
) -> Result<Vec<Diagnostic>, CommandError> {
    let mut diagnostics = Vec::new();
    let (_, configuration) = stage_1(ports, root, &mut diagnostics)?;
    // What stage 1 refuses hides no other finding, as long as the file is TOML.
    let Some(configuration) = configuration.or_else(|| written(ports, root)) else {
        return Ok(diagnostics);
    };
    let copy = CopyToVerify {
        directory,
        configuration: &configuration,
        scratch,
    };
    let findings = mergus_upkeep::verify(ports.upkeep(), copy)?;
    diagnostics.extend(findings);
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
        own_store: None,
        environment: None,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_sim::SimEnvironment;

    use super::temporary;

    #[test]
    fn mg_req_1551_the_copies_are_opened_in_the_temporary_directory_of_the_system() {
        let variable = if cfg!(windows) { "TMP" } else { "TMPDIR" };
        let named = SimEnvironment::new([(variable, "/given")], None);
        assert_eq!(temporary(&named), Path::new("/given"));
        for environment in [
            SimEnvironment::new([(variable, "")], None),
            SimEnvironment::new([("PATH", "/usr/bin")], None),
        ] {
            assert!(temporary(&environment).is_absolute());
        }
    }
}
