//! What a command says and checks of a project without a semantic model, which publishes
//! without Menura (MG-REQ-0751), and the Menura of a project with one (MG-REQ-0221).

use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_ports::FileSystem;
use mergus_project::{Configuration, PROD};
use mergus_publish::{Finder, Found, MenuraArchive, MenuraError, current_manifest, semantic_model};

use crate::commands::ports::Ports;
use crate::commands::project::cache_of;

/// The code of a project that lost the semantic model its environment was published with
/// (MG-REQ-0751.4).
const LOST: &str = "MG-0721";

/// What `run`, `plan` and `status` say of a project without a semantic model (MG-REQ-0751.5).
pub(crate) const NONE: &str = "This project has no metrics: it publishes its tables alone, \
     without Menura; to add metrics, put an Ossie model in `ossie/`.";

/// Whether the project at `root` has no semantic model. One half set up, or that cannot be read,
/// is a model: the command that needs it says so.
pub(crate) fn none(files: &dyn FileSystem, root: &Path) -> bool {
    matches!(semantic_model(files, root), Ok(None))
}

/// The error of the project at `root`, without a semantic model, when the current manifest of
/// `environment`, whose configuration is `configuration`, was published with one: its metrics
/// would lose their protection. `None` when nothing is lost. A manifest that cannot be read is
/// the error of the command that needs it.
pub(crate) fn lost(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    environment: &str,
) -> Option<Diagnostic> {
    if !none(files, root) {
        return None;
    }
    let manifest = current_manifest(files, root, configuration, environment).ok()??;
    manifest.model_hash.as_ref()?;
    let message = format!(
        "the current manifest {} of `{environment}` was published with a semantic model, and the \
         project has none: `ossie/latest` does not exist, and its metrics would no longer be \
         checked; nothing was executed",
        manifest.manifest_id
    );
    Some(Diagnostic::of_code(LOST, message))
}

/// [`lost`] of the environment `prod` of the project at `root`, which a promotion publishes to.
pub(crate) fn lost_by_prod(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Option<Diagnostic> {
    let prod = configuration.for_environment(PROD).ok()?;
    lost(files, root, &prod, PROD)
}

/// Finds the Menura that checks the semantic model `model` of the project at `root`, downloading
/// it when `may_download` and none is on the machine (MG-REQ-0221).
///
/// # Errors
///
/// Fails as [`Finder::find`] does.
pub(crate) fn menura(
    ports: &Ports<'_>,
    root: &Path,
    model: &Path,
    may_download: bool,
) -> Result<Found, MenuraError> {
    let cache =
        cache_of(ports.files, root).or_else(|| Some(ports.environment.cache_dir()?.join("mergus")));
    Finder {
        process: ports.process,
        environment: ports.environment,
        files: ports.files,
        network: ports.network,
        project: root,
        cache: cache.as_deref(),
        archive: MenuraArchive::of_this_platform(),
        may_download,
    }
    .find(model)
}
