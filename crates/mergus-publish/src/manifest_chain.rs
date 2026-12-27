//! The manifest chain of an environment as `mergus audit verify` walks it (MG-REQ-1054.3):
//! from the pointer back through `previous_manifest_id`, checking `hash` and `previous_hash`
//! (MG-REQ-0250), and the current manifest of an environment that `mergus status` reads
//! (MG-REQ-1229). Nothing is written.

use std::path::Path;

use std::collections::BTreeSet;

use mergus_adapter_ducklake::{Profile, Zone, resolve_location, zone_storage};
use mergus_catalog::{CatalogError, CatalogStore, ChainError, ManifestId, manifest_hash, stale_at};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{Text, Told, canonical_json, displayed, text};
use mergus_ports::{FileSystem, Timestamp};
use mergus_project::Configuration;
use serde_json::Value;

use crate::Previous;

/// What the walk of a manifest chain found: how many manifests it read, and every manifest
/// that breaks the chain (MG-REQ-1054.4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManifestChain {
    /// How many manifests the walk read: 0 when the project has no gold or the environment
    /// no pointer.
    pub length: usize,
    /// Every manifest that does not verify, or that is missing, from the pointer back.
    pub broken: Vec<BrokenManifest>,
}

/// A manifest that breaks the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrokenManifest {
    /// The manifest named.
    pub manifest_id: String,
    /// What is wrong, naming it.
    pub reason: String,
}

/// Why the manifest chain cannot be read at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManifestChainError {
    /// The gold is of profile `cloud`, whose catalog this release does not read.
    CloudGold,
    /// The pointer or a manifest cannot be read.
    Unreadable {
        /// The environment.
        environment: String,
        /// The store error.
        reason: String,
    },
}

impl Told for ManifestChainError {
    fn text(&self) -> Text {
        match self {
            Self::CloudGold => text!("publish-cloud-gold"),
            Self::Unreadable {
                environment,
                reason,
            } => text!("publish-unreadable", environment, reason),
        }
    }
}

displayed!(ManifestChainError);

/// Walks the manifest chain of `environment` in the gold that `configuration` declares, its
/// relative location resolved against `root`.
///
/// # Errors
///
/// Fails with [`ManifestChainError::CloudGold`] for a `cloud` gold, and with
/// [`ManifestChainError::Unreadable`] when the pointer or a manifest cannot be read.
pub fn manifest_chain(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    environment: &str,
) -> Result<ManifestChain, ManifestChainError> {
    let Some(gold) = zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
    else {
        return Ok(ManifestChain::default());
    };
    if gold.profile == Profile::Cloud {
        return Err(ManifestChainError::CloudGold);
    }
    let unreadable = |error: CatalogError| ManifestChainError::Unreadable {
        environment: environment.to_owned(),
        reason: error.to_string(),
    };
    let catalog = CatalogStore::local(files, &resolve_location(root, &gold.location));
    let head = catalog.latest(environment).map_err(unreadable)?;
    walk(&catalog, head).map_err(unreadable)
}

/// The current manifest of `environment`, the one its pointer `envs/<name>/latest` names in
/// the gold that `configuration` declares, its relative location resolved against `root`;
/// `None` when the project has no gold or the pointer does not exist (MG-REQ-1229).
///
/// # Errors
///
/// Fails with [`ManifestChainError::CloudGold`] for a `cloud` gold, and with
/// [`ManifestChainError::Unreadable`] when the pointer or the manifest cannot be read.
pub fn current_manifest(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    environment: &str,
) -> Result<Option<MergusManifest>, ManifestChainError> {
    let Some(gold) = zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
    else {
        return Ok(None);
    };
    if gold.profile == Profile::Cloud {
        return Err(ManifestChainError::CloudGold);
    }
    let catalog = CatalogStore::local(files, &resolve_location(root, &gold.location));
    let current =
        Previous::read(&catalog, environment).map_err(|error| ManifestChainError::Unreadable {
            environment: environment.to_owned(),
            reason: error.to_string(),
        })?;
    Ok(current.map(|current| current.manifest().clone()))
}

/// The names of the tables of `manifest` older than their freshness target at `now`, as
/// `mergus_catalog::stale_at` judges them (MG-REQ-1121.2, MG-REQ-0259.3).
#[must_use]
pub fn stale_tables(manifest: &MergusManifest, now: Timestamp) -> BTreeSet<String> {
    manifest
        .tables
        .iter()
        .filter(|table| stale_at(&table.freshness, now))
        .map(|table| table.name.clone())
        .collect()
}

/// Walks the chain back from `head`, recording every manifest that breaks it. A manifest
/// whose content does not verify still names its predecessor, so the walk goes on; it stops
/// at a manifest that is missing, unreadable as JSON, or met twice.
fn walk(
    catalog: &CatalogStore<'_>,
    head: Option<ManifestId>,
) -> Result<ManifestChain, CatalogError> {
    let mut chain = ManifestChain::default();
    let mut seen = BTreeSet::new();
    let mut next = head;
    // The `previous_hash` of the successor just read, and that successor.
    let mut expected: Option<(Option<String>, ManifestId)> = None;
    while let Some(id) = next.take() {
        if !seen.insert(id.clone()) {
            chain.broken(&ChainError::Loop {
                manifest_id: id.to_string(),
            });
            break;
        }
        let Some((bytes, manifest)) = chain.read(catalog, &id)? else {
            break;
        };
        let hash = manifest
            .get(HASH)
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some((previous_hash, successor)) = expected.take()
            && previous_hash != hash
        {
            chain.broken(&ChainError::BrokenLink {
                manifest_id: successor.to_string(),
            });
        }
        chain.check(&id, &bytes, &manifest, hash.as_deref());
        next = previous_id(&manifest);
        let previous_hash = manifest.get(PREVIOUS_HASH).and_then(Value::as_str);
        if next.is_none() && previous_hash.is_some() {
            chain.broken(&ChainError::BrokenLink {
                manifest_id: id.to_string(),
            });
        }
        expected = next
            .as_ref()
            .map(|_| (previous_hash.map(str::to_owned), id));
    }
    Ok(chain)
}

impl ManifestChain {
    /// Reads the manifest `id` and counts it; `None`, recorded as broken, when it is missing
    /// or not JSON, which ends the walk.
    fn read(
        &mut self,
        catalog: &CatalogStore<'_>,
        id: &ManifestId,
    ) -> Result<Option<(Vec<u8>, Value)>, CatalogError> {
        let manifest_id = id.to_string();
        let bytes = match catalog.read_manifest(id) {
            Ok(bytes) => bytes,
            Err(CatalogError::NotFound { .. }) => {
                self.broken(&ChainError::Missing { manifest_id });
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        self.length += 1;
        let Ok(manifest) = serde_json::from_slice::<Value>(&bytes) else {
            let reason = text!("publish-not-json");
            self.broken(&ChainError::Malformed {
                manifest_id,
                reason,
            });
            return Ok(None);
        };
        Ok(Some((bytes, manifest)))
    }

    /// Records `error`, which names the manifest that breaks the chain.
    fn broken(&mut self, error: &ChainError) {
        self.broken.push(BrokenManifest {
            manifest_id: named(error).to_owned(),
            reason: error.to_string(),
        });
    }

    /// Checks the manifest `id` read as `bytes`: its file is its canonical JSON
    /// (MG-REQ-0250.3) and its `hash` the hash of its content (MG-REQ-0250.1).
    fn check(&mut self, id: &ManifestId, bytes: &[u8], manifest: &Value, hash: Option<&str>) {
        let manifest_id = id.to_string();
        if canonical_json(manifest).as_bytes() != bytes {
            self.broken(&ChainError::NotCanonical { manifest_id });
        } else if hash.is_none() || manifest_hash(manifest).ok().as_deref() != hash {
            self.broken(&ChainError::Changed { manifest_id });
        }
    }
}

/// The manifest `manifest` names in `previous_manifest_id`, `None` when it names none or one
/// that is not an identifier.
fn previous_id(manifest: &Value) -> Option<ManifestId> {
    manifest
        .get(PREVIOUS_ID)
        .and_then(Value::as_str)
        .and_then(ManifestId::parse)
}

/// The member that holds the hash of a manifest (MG-REQ-0250.1).
const HASH: &str = "hash";

/// The member that holds the hash of its predecessor (MG-REQ-0250.2).
const PREVIOUS_HASH: &str = "previous_hash";

/// The member that names its predecessor.
const PREVIOUS_ID: &str = "previous_manifest_id";

/// The manifest `error` names.
fn named(error: &ChainError) -> &str {
    match error {
        ChainError::Malformed { manifest_id, .. }
        | ChainError::Missing { manifest_id }
        | ChainError::Changed { manifest_id }
        | ChainError::NotCanonical { manifest_id }
        | ChainError::BrokenLink { manifest_id }
        | ChainError::Loop { manifest_id }
        | ChainError::Location { manifest_id, .. } => manifest_id,
        ChainError::Store(_) => "",
    }
}
