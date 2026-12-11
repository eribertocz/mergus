//! The manifest chain of an environment as `mergus audit verify` walks it (MG-REQ-1054.3):
//! from the pointer back through `previous_manifest_id`, checking `hash` and `previous_hash`
//! (MG-REQ-0250). Nothing is written.

use std::path::Path;

use mergus_catalog::{CatalogStore, ChainError, verify_chain};
use mergus_ports::FileSystem;
use mergus_project::Configuration;

use crate::stage6::resolve;
use crate::{Profile, Zone, zone_storage};

/// What the walk of a manifest chain found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestChain {
    /// Every manifest verifies; the chain holds this many, 0 when the project has no gold or
    /// the environment no pointer.
    Verified(usize),
    /// A manifest does not verify, or the previous manifest it names is missing.
    Broken {
        /// The manifest named.
        manifest_id: String,
        /// What is wrong, naming it.
        reason: String,
    },
}

/// Why the manifest chain cannot be read at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManifestChainError {
    /// The gold is of profile `cloud`, whose catalog this release does not read.
    #[error("the manifests of a `cloud` gold cannot be read by this release")]
    CloudGold,
    /// The pointer or a manifest cannot be read.
    #[error("the manifests of the environment `{environment}` cannot be read: {reason}")]
    Unreadable {
        /// The environment.
        environment: String,
        /// The store error.
        reason: String,
    },
}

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
        return Ok(ManifestChain::Verified(0));
    };
    if gold.profile == Profile::Cloud {
        return Err(ManifestChainError::CloudGold);
    }
    let unreadable = |reason: String| ManifestChainError::Unreadable {
        environment: environment.to_owned(),
        reason,
    };
    let catalog = CatalogStore::local(files, &resolve(root, &gold.location));
    let Some(head) = catalog
        .latest(environment)
        .map_err(|error| unreadable(error.to_string()))?
    else {
        return Ok(ManifestChain::Verified(0));
    };
    match verify_chain(&catalog, &head) {
        Ok(length) => Ok(ManifestChain::Verified(length)),
        Err(ChainError::Store(error)) => Err(unreadable(error.to_string())),
        Err(error) => Ok(ManifestChain::Broken {
            manifest_id: named(&error).to_owned(),
            reason: error.to_string(),
        }),
    }
}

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
