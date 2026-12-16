//! Every stored manifest of an environment, with its withdrawn marker, from which the moves of
//! its pointer are read (MG-REQ-1123.2, MG-REQ-0256). Nothing is written.

use mergus_ports::PortError;
use serde_json::Value;

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout;
use crate::store::{Backend, CatalogStore, join, shown};
use crate::withdrawn::Withdrawal;

/// What a manifest file name ends with.
const EXTENSION: &str = ".json";

/// A stored manifest of an environment, and its withdrawn marker when it was withdrawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredManifest {
    /// Its identifier.
    pub id: ManifestId,
    /// Its bytes, as stored.
    pub bytes: Vec<u8>,
    /// Its withdrawn marker; `None` when it was never withdrawn.
    pub withdrawal: Option<Withdrawal>,
}

impl CatalogStore<'_> {
    /// Returns every stored manifest whose member `environment` is `environment`, sorted by
    /// `manifest_id`, each with its withdrawn marker (MG-REQ-0256). A manifest whose
    /// `environment` cannot be read is returned too, for the caller to refuse when it reads
    /// it. A name under the manifests that is not `<manifest_id>.json` is not a manifest and
    /// is passed over.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedWithdrawal`] when a marker is malformed, and with
    /// [`CatalogError::Port`] when the port fails.
    pub fn manifests(&self, environment: &str) -> Result<Vec<StoredManifest>, CatalogError> {
        let mut stored = Vec::new();
        for id in self.manifest_ids()? {
            let bytes = self.read_manifest(&id)?;
            let named = serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|value| value.get("environment")?.as_str().map(str::to_owned));
            if named.is_some_and(|named| named != environment) {
                continue;
            }
            let withdrawal = self.withdrawal(environment, &id)?;
            stored.push(StoredManifest {
                id,
                bytes,
                withdrawal,
            });
        }
        Ok(stored)
    }

    /// The id of every stored manifest, sorted; none when the catalog has no manifest.
    fn manifest_ids(&self) -> Result<Vec<ManifestId>, CatalogError> {
        let parts = layout::manifests();
        let names: Vec<String> = match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &parts);
                match fs.list_dir(&directory) {
                    Ok(paths) => paths
                        .iter()
                        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
                        .collect(),
                    Err(PortError::NotFound(_)) => Vec::new(),
                    Err(error) => return Err(CatalogError::port(&shown(&directory), error)),
                }
            }
            Backend::Objects { store, root } => {
                let prefix = format!("{root}{}/", parts.join("/"));
                store
                    .list(&prefix)
                    .map_err(|error| CatalogError::port(&prefix, error))?
                    .iter()
                    .filter_map(|key| key.strip_prefix(&prefix).map(str::to_owned))
                    .collect()
            }
        };
        let mut ids: Vec<ManifestId> = names
            .iter()
            .filter_map(|name| name.strip_suffix(EXTENSION))
            .filter_map(ManifestId::parse)
            .collect();
        ids.sort();
        Ok(ids)
    }
}
