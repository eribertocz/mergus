//! Every stored manifest of an environment, with its withdrawn marker, from which the moves of
//! its pointer are read (MG-REQ-1123.2, MG-REQ-0256). Nothing is written.

use mergus_ports::{PortError, Timestamp};
use serde_json::Value;

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout;
use crate::store::{Backend, CatalogStore, join, shown};
use crate::time::parse_rfc3339;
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

/// The manifest the pointer of an environment named at an instant (MG-REQ-1123.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestAt {
    /// Its identifier.
    pub id: ManifestId,
    /// Its bytes, as stored.
    pub bytes: Vec<u8>,
    /// Whether its withdrawn marker has a `withdrawn_at` after the instant.
    pub withdrawn_later: bool,
}

/// How the pointer moved; a withdrawal sorts after a publication at the same instant, since
/// a rollback withdraws manifests already published.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Move {
    /// A manifest was published: the pointer moved to it at its `published_at`.
    Published,
    /// A manifest was withdrawn: the pointer moved to its `replaced_by` at its `withdrawn_at`.
    Withdrawn,
}

impl CatalogStore<'_> {
    /// Returns the manifest the pointer of `environment` named at `at`: the target of the
    /// last move at or before `at`, where the pointer moves at each manifest's `published_at`
    /// to that manifest and at each withdrawn marker's `withdrawn_at` to its `replaced_by`
    /// (MG-REQ-1123.2, MG-REQ-0256). `None` when it had not moved by then. A manifest whose
    /// `published_at` cannot be read, or a marker whose `withdrawn_at` cannot, makes no move.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::NotFound`] when the manifest a marker names is not stored,
    /// and as [`CatalogStore::manifests`] does.
    pub fn manifest_at(
        &self,
        environment: &str,
        at: Timestamp,
    ) -> Result<Option<ManifestAt>, CatalogError> {
        let stored = self.manifests(environment)?;
        let mut moves: Vec<(Timestamp, Move, ManifestId)> = Vec::new();
        for manifest in &stored {
            if let Some(published) = member(&manifest.bytes, "published_at") {
                moves.push((published, Move::Published, manifest.id.clone()));
            }
            if let Some(marker) = &manifest.withdrawal
                && let Some(withdrawn) = parse_rfc3339(&marker.withdrawn_at)
            {
                moves.push((withdrawn, Move::Withdrawn, marker.replaced_by.clone()));
            }
        }
        moves.sort();
        let Some((_, _, id)) = moves.into_iter().rev().find(|(when, _, _)| *when <= at) else {
            return Ok(None);
        };
        let named = stored.into_iter().find(|manifest| manifest.id == id);
        let (bytes, withdrawal) = match named {
            Some(manifest) => (manifest.bytes, manifest.withdrawal),
            None => (self.read_manifest(&id)?, self.withdrawal(environment, &id)?),
        };
        let withdrawn_later = withdrawal
            .and_then(|marker| parse_rfc3339(&marker.withdrawn_at))
            .is_some_and(|withdrawn| withdrawn > at);
        Ok(Some(ManifestAt {
            id,
            bytes,
            withdrawn_later,
        }))
    }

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

/// The instant the text member `name` of the manifest `bytes` writes, `None` when it has none.
fn member(bytes: &[u8], name: &str) -> Option<Timestamp> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    parse_rfc3339(value.get(name)?.as_str()?)
}
