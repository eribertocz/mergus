//! `mergus audit verify [--env <name>]`: walks the hash chains of the audit log and of the
//! manifests of an environment and reports every break (MG-REQ-1054.3 to MG-REQ-1054.5). It
//! changes nothing and writes no journal.

use std::path::Path;

use crate::manifest_chain;
use mergus_ops::OpsSettings;
use mergus_ports::{FileSystem, PortError};
use mergus_project::{Configuration, read_configuration};
use mergus_security::verify_audit;

use crate::commands::diagnostic::{Diagnostic, Location};
use crate::commands::error::CliError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::validate::collect;

/// The code of an audit line that breaks the chain (MG-REQ-1054.4).
const AUDIT_BROKEN: &str = "MG-1015";

/// The code of a manifest that breaks the chain (MG-REQ-1054.4).
const MANIFEST_BROKEN: &str = "MG-1016";

/// Runs `audit verify` and returns its findings. With none, it prints the length of each
/// chain (MG-REQ-1054.5).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the audit log or the manifests cannot be read.
pub fn audit_verify(
    ports: &Ports<'_>,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let environment = ports.env;
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(diagnostics);
    };
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let entries = audit_findings(ports, &root, &settings.audit(), &mut diagnostics)?;
    // An undeclared environment stopped the command before it ran (MG-REQ-1206.3).
    let Ok(seen) = configuration.for_environment(environment) else {
        return Ok(diagnostics);
    };
    let (length, broken) = manifest_findings(ports.files, &root, &seen, environment)?;
    diagnostics.extend(broken);
    if diagnostics.is_empty() {
        output.report(&format!(
            "audit: {}\nmanifests {environment}: {}\n",
            counted(entries, "entry", "entries"),
            counted(length, MANIFEST, &format!("{MANIFEST}s")),
        ))?;
    }
    Ok(diagnostics)
}

/// Walks the manifest chain of `environment`, which sees `seen`, and returns its length and a
/// diagnostic `MG-1016` for each manifest that breaks it.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the manifests cannot be read.
pub fn manifest_findings(
    files: &dyn FileSystem,
    root: &Path,
    seen: &Configuration,
    environment: &str,
) -> Result<(usize, Vec<Diagnostic>), CliError> {
    let chain = manifest_chain(files, root, seen, environment)
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    let broken = chain.broken.iter().map(|broken| {
        Diagnostic::of_code(
            MANIFEST_BROKEN,
            format!(
                "the manifest `{}` of the environment `{environment}` breaks its hash chain: {}",
                broken.manifest_id, broken.reason
            ),
        )
    });
    Ok((chain.length, broken.collect()))
}

/// Walks the audit log at `path` and adds a diagnostic `MG-1015` for each line that breaks
/// its chain; returns how many lines it holds. A missing log is an empty chain.
pub fn audit_findings(
    ports: &Ports<'_>,
    root: &Path,
    path: &Path,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<usize, CliError> {
    let log = match ports.files.read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(PortError::NotFound(_)) => String::new(),
        Err(error) => return Err(CliError::Unreadable(error.to_string())),
    };
    let audit = verify_audit(&log);
    let file = relative(root, path);
    diagnostics.extend(audit.findings.iter().map(|finding| {
        let mut diagnostic = Diagnostic::of_code(
            AUDIT_BROKEN,
            format!(
                "line {} of the audit log `{file}` breaks its hash chain: {}",
                finding.line, finding.reason
            ),
        );
        diagnostic.location = Some(Location {
            file: file.clone(),
            line: Some(finding.line),
            column: None,
        });
        diagnostic
    }));
    Ok(audit.entries)
}

/// The noun of the manifest line (MG-REQ-1054.5); its plural adds `s`.
const MANIFEST: &str = "manifest";

/// `<n> <one>` when `n` is 1, `<n> <many>` otherwise.
fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `path` relative to `root`, with `/` separators (MG-REQ-0296.4).
fn relative(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
