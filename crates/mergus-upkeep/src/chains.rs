//! The hash chains of the audit log and of the manifests of an environment (MG-REQ-1054).

use std::path::Path;

use mergus_contracts::{Diagnostic, Told, text};
use mergus_ops::OpsPlace;
use mergus_ports::FileSystem;
use mergus_project::Configuration;
use mergus_publish::manifest_chain;
use mergus_security::verify_audit;

use crate::UpkeepError;

/// The code of an audit line that breaks the chain (MG-REQ-1054.4).
const AUDIT_BROKEN: &str = "MG-1015";

/// The code of a manifest that breaks the chain (MG-REQ-1054.4).
const MANIFEST_BROKEN: &str = "MG-1016";

/// Walks the manifest chain of `environment`, which sees `seen`, and returns its length and a
/// finding `MG-1016` for each manifest that breaks it.
///
/// # Errors
///
/// Fails with [`UpkeepError::Unreadable`] when the manifests cannot be read.
pub fn environment_chain(
    files: &dyn FileSystem,
    root: &Path,
    seen: &Configuration,
    environment: &str,
) -> Result<(usize, Vec<Diagnostic>), UpkeepError> {
    let chain = manifest_chain(files, root, seen, environment)
        .map_err(|error| UpkeepError::Unreadable(error.text()))?;
    let broken = chain.broken.iter().map(|broken| {
        Diagnostic::of_code(
            MANIFEST_BROKEN,
            text!(
                "upkeep-manifest-chain",
                manifest = &broken.manifest_id,
                environment,
                reason = &broken.reason
            ),
        )
    });
    Ok((chain.length, broken.collect()))
}

/// Walks `log`, the audit log of the operations at `place` of the project at `root`, and returns
/// how many lines it holds and a finding `MG-1015` for each line that breaks its chain. An empty
/// log is an empty chain.
#[must_use]
pub fn audit_chain(log: &str, root: &Path, place: &OpsPlace) -> (usize, Vec<Diagnostic>) {
    let audit = verify_audit(log);
    let file = match place.file() {
        Some(file) => relative(root, file),
        None => place.name(),
    };
    let broken = audit.findings.iter().map(|finding| {
        Diagnostic::of_code(
            AUDIT_BROKEN,
            text!(
                "upkeep-audit-chain",
                line = &finding.line,
                file = &file,
                reason = &finding.reason
            ),
        )
    });
    (audit.entries, broken.collect())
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
