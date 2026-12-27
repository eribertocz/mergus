//! The pinned read of a table version that a manifest references (MG-REQ-0252).

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeSet;

use mergus_adapter::{AdapterError, BatchStream, StorageAdapter, VersionRef};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::store::CatalogStore;

/// The code of a pinned version that has expired (MG-REQ-0252.1).
const EXPIRED: &str = "MG-0204";

/// The code of a pinned version that never existed (MG-REQ-0252.1).
const NEVER_EXISTED: &str = "MG-0205";

/// Why a pinned read failed. It never returns other data than the version asked for.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// A manifest of the environment pinned the table at the version, which the storage no
    /// longer holds: it has expired (MG-REQ-0252.1).
    Expired {
        /// The physical table.
        table: String,
        /// The version.
        version: String,
    },
    /// No manifest of the environment pinned the table at the version, and the storage does
    /// not hold it: it never existed (MG-REQ-0252.1).
    NeverExisted {
        /// The physical table.
        table: String,
        /// The version.
        version: String,
    },
    /// A manifest of the chain could not be read or parsed while classifying the failure.
    Manifest {
        /// The manifest.
        manifest_id: String,
        /// Why.
        reason: Text,
    },
    /// The catalog store failed.
    Store(CatalogError),
    /// The storage failed for another reason.
    Adapter(AdapterError),
}

impl ReadError {
    /// Returns the `MG-####` code of the error: `MG-0204` for an expired version, `MG-0205`
    /// for one that never existed, the code of the store error for [`ReadError::Store`], and
    /// `None` for the others, which the caller reports with its own code.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Expired { .. } => Some(EXPIRED),
            Self::NeverExisted { .. } => Some(NEVER_EXISTED),
            Self::Store(error) => error.code(),
            Self::Manifest { .. } | Self::Adapter(_) => None,
        }
    }
}

impl Told for ReadError {
    fn text(&self) -> Text {
        match self {
            Self::Expired { table, version } => text!("catalog-expired", table, version),
            Self::NeverExisted { table, version } => text!("catalog-never-existed", table, version),
            Self::Manifest {
                manifest_id,
                reason,
            } => text!("catalog-manifest", manifest_id, reason),
            Self::Store(error) => error.text(),
            Self::Adapter(error) => error.text(),
        }
    }
}

displayed!(ReadError);

impl CatalogStore<'_> {
    /// Reads the physical `table` at `version` with `adapter`, the store of its catalog.
    ///
    /// When the storage holds no such version, the error tells an expired version from one
    /// that never existed by the manifests of `environment`: a version that one of them pins
    /// the table at was committed before that manifest was published (INV-01), so it has
    /// expired; any other never existed (MG-REQ-0252.1).
    ///
    /// # Errors
    ///
    /// Fails with [`ReadError::Expired`] or [`ReadError::NeverExisted`] when the version
    /// cannot be read, with [`ReadError::Store`] or [`ReadError::Manifest`] when the chain
    /// of manifests cannot be read, and with [`ReadError::Adapter`] for any other failure.
    pub fn read_pinned(
        &self,
        adapter: &dyn StorageAdapter,
        environment: &str,
        table: &str,
        version: &VersionRef,
    ) -> Result<BatchStream, ReadError> {
        match adapter.read_at(table, version) {
            Ok(stream) => Ok(stream),
            Err(AdapterError::VersionUnavailable { .. }) => {
                let table = table.to_owned();
                let pinned = self.ever_pinned(environment, &table, version.as_str())?;
                let version = version.as_str().to_owned();
                Err(if pinned {
                    ReadError::Expired { table, version }
                } else {
                    ReadError::NeverExisted { table, version }
                })
            }
            Err(error) => Err(ReadError::Adapter(error)),
        }
    }

    /// Whether a manifest of `environment`, from its latest back to its first, pins the
    /// physical `table` at `version`.
    fn ever_pinned(
        &self,
        environment: &str,
        table: &str,
        version: &str,
    ) -> Result<bool, ReadError> {
        let mut seen = BTreeSet::new();
        let mut next = self.latest(environment).map_err(ReadError::Store)?;
        while let Some(id) = next {
            if !seen.insert(id.clone()) {
                break;
            }
            let manifest = self.parsed(&id)?;
            let pins = manifest.tables.iter().any(|entry| {
                entry.physical == table
                    && [&entry.pin.snapshot_id, &entry.pin.version]
                        .iter()
                        .any(|pinned| pinned.as_deref() == Some(version))
            });
            if pins {
                return Ok(true);
            }
            next = match manifest.previous_manifest_id.as_deref() {
                None => None,
                Some(text) => Some(
                    ManifestId::parse(text)
                        .ok_or_else(|| manifest_error(&id, text!("catalog-previous-not-valid")))?,
                ),
            };
        }
        Ok(false)
    }

    fn parsed(&self, id: &ManifestId) -> Result<MergusManifest, ReadError> {
        let bytes = self.read_manifest(id).map_err(ReadError::Store)?;
        serde_json::from_slice(&bytes)
            .map_err(|error| manifest_error(id, Text::verbatim(error.to_string())))
    }
}

fn manifest_error(id: &ManifestId, reason: Text) -> ReadError {
    ReadError::Manifest {
        manifest_id: id.to_string(),
        reason: reason,
    }
}
