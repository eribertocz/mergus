//! A project without a semantic model, which publishes without Menura (MG-REQ-0751).

use std::path::Path;

use mergus_contracts::{Diagnostic, text};
use mergus_ports::FileSystem;
use mergus_project::{Configuration, PROD};

use crate::{current_manifest, semantic_model};

/// The code of a project that lost the semantic model its environment was published with
/// (MG-REQ-0751.4).
const LOST: &str = "MG-0721";

/// Whether the project at `root` has no semantic model. One half set up, or that cannot be read,
/// is a model: the command that needs it says so.
#[must_use]
pub fn without_metrics(files: &dyn FileSystem, root: &Path) -> bool {
    matches!(semantic_model(files, root), Ok(None))
}

/// The error of the project at `root`, without a semantic model, when the current manifest of
/// `environment`, whose configuration is `configuration`, was published with one: its metrics
/// would lose their protection. `None` when nothing is lost. A manifest that cannot be read is
/// the error of the command that needs it.
#[must_use]
pub fn lost_metrics(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    environment: &str,
) -> Option<Diagnostic> {
    if !without_metrics(files, root) {
        return None;
    }
    let manifest = current_manifest(files, root, configuration, environment).ok()??;
    manifest.model_hash.as_ref()?;
    let message = text!(
        "publish-model-lost",
        manifest = &manifest.manifest_id,
        environment
    );
    Some(Diagnostic::of_code(LOST, message))
}

/// [`lost_metrics`] of the environment `prod` of the project at `root`, which a promotion publishes to.
#[must_use]
pub fn lost_by_prod(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Option<Diagnostic> {
    let prod = configuration.for_environment(PROD).ok()?;
    lost_metrics(files, root, &prod, PROD)
}
