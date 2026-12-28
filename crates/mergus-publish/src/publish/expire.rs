//! The expiry of gold: it keeps every version a live manifest or a manifest inside the
//! rollback window references (MG-REQ-0904, MG-REQ-0288).

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeSet;
use std::time::Duration;

use mergus_adapter::{Retention, StorageAdapter, VersionRef};
use mergus_catalog::{CatalogError, CatalogStore, ChainError, ManifestId, rfc3339};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::Timestamp;

use super::manifest::read_manifest;

/// Why gold was not expired.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExpireError {
    /// The pointer or a manifest of the chain cannot be read.
    Catalog(#[from] CatalogError),
    /// A manifest of the chain is not a manifest, or the chain loops.
    Chain(#[from] ChainError),
    /// The gold adapter failed.
    Gold(Text),
}

impl Told for ExpireError {
    fn text(&self) -> Text {
        match self {
            Self::Catalog(error) => text!("publish-expire-catalog", error),
            Self::Chain(error) => text!("publish-expire-chain", error),
            Self::Gold(detail) => text!("publish-expire-gold", detail),
        }
    }
}

displayed!(ExpireError);

/// Expires the gold of `environment` with `gold`: walks the chain of manifests from the one
/// the pointer names, and keeps every version the live manifest references and every
/// version a manifest whose `readable_until` is after `now` references (MG-REQ-0904). The
/// versions a manifest references are its catalogs' snapshots and its tables' data
/// versions. Returns the retention given to the adapter.
///
/// # Errors
///
/// Fails with [`ExpireError`] when a manifest cannot be read or the adapter fails; nothing
/// is expired before every manifest is read.
pub fn expire_gold(
    gold: &mut dyn StorageAdapter,
    catalog: &CatalogStore<'_>,
    environment: &str,
    now: Timestamp,
    window: Duration,
) -> Result<Retention, ExpireError> {
    let now = rfc3339(now);
    let mut kept = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut next = catalog.latest(environment)?;
    let mut live = true;
    while let Some(id) = next {
        if !seen.insert(id.clone()) {
            return Err(ChainError::Malformed {
                manifest_id: id.as_str().to_owned(),
                reason: text!("publish-chain-loops"),
            }
            .into());
        }
        let manifest = read_manifest(&id, &catalog.read_manifest(&id)?)?;
        if live || manifest.readable_until > now {
            kept.extend(versions(&manifest));
        }
        live = false;
        next = previous_id(&id, &manifest)?;
    }
    let retention = Retention {
        live: kept.into_iter().collect(),
        rollback_window: window,
    };
    gold.expire(&retention)
        .map_err(|error| ExpireError::Gold(error.text()))?;
    Ok(retention)
}

/// The versions `manifest` references.
fn versions(manifest: &MergusManifest) -> impl Iterator<Item = VersionRef> + '_ {
    let catalogs = manifest.catalogs.iter().map(|catalog| &catalog.snapshot_id);
    let tables = manifest
        .tables
        .iter()
        .filter_map(|table| table.data_version.as_ref());
    catalogs.chain(tables).map(VersionRef::new)
}

fn previous_id(
    id: &ManifestId,
    manifest: &MergusManifest,
) -> Result<Option<ManifestId>, ChainError> {
    manifest
        .previous_manifest_id
        .as_deref()
        .map(|previous| {
            ManifestId::parse(previous).ok_or_else(|| ChainError::Malformed {
                manifest_id: id.as_str().to_owned(),
                reason: text!("publish-not-an-identifier", previous),
            })
        })
        .transpose()
}
