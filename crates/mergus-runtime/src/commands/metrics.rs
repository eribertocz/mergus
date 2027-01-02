//! The Menura of a project with a semantic model (MG-REQ-0221).

use std::path::Path;

use mergus_publish::{Finder, Found, MenuraArchive, MenuraError};

use crate::commands::ports::Ports;
use crate::commands::project::cache_folder;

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
    let cache = cache_folder(ports.environment, ports.files, root);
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
