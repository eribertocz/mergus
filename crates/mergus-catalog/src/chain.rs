//! The hash chain of the manifests of an environment (MG-REQ-0250).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::hash::sha256_hex;
use mergus_contracts::{Text, Told, canonical_json, displayed, text, validate_manifest};
use serde_json::{Map, Value};

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout::DocumentId;
use crate::location::{LocationError, check_location};
use crate::pin::check_catalogs;
use crate::store::CatalogStore;

/// The member that holds the hash of a manifest.
const HASH: &str = "hash";

/// The member that holds the hash of its predecessor.
const PREVIOUS_HASH: &str = "previous_hash";

/// The member that names its predecessor.
const PREVIOUS_ID: &str = "previous_manifest_id";

/// The member that names the manifest itself.
const ID: &str = "manifest_id";

/// The code of a manifest whose location carries a credential (MG-REQ-0254.6).
const REFUSED_LOCATION: &str = "MG-0202";

/// Why a chain of manifests does not verify. Each names the manifest where it breaks.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChainError {
    /// The manifest is not a JSON object with the members of the chain.
    Malformed {
        /// The manifest.
        manifest_id: String,
        /// What is wrong with it.
        reason: Text,
    },
    /// A manifest of the chain is not stored.
    Missing {
        /// The missing manifest.
        manifest_id: String,
    },
    /// The hash of the manifest is not the hash of its content: it was changed.
    Changed {
        /// The changed manifest.
        manifest_id: String,
    },
    /// The file of the manifest is not exactly its canonical JSON (MG-REQ-0250.3).
    NotCanonical {
        /// The manifest.
        manifest_id: String,
    },
    /// The `previous_hash` of the manifest is not the `hash` of its predecessor
    /// (MG-REQ-0250.2).
    BrokenLink {
        /// The manifest whose link is broken.
        manifest_id: String,
    },
    /// The chain comes back to a manifest it already passed.
    Loop {
        /// The manifest met twice.
        manifest_id: String,
    },
    /// A table or catalog location carries a credential (MG-REQ-0254). The error names the
    /// member, never the value.
    Location {
        /// The manifest.
        manifest_id: String,
        /// The JSON pointer of the location.
        pointer: String,
        /// Why it is refused.
        error: LocationError,
    },
    /// The store failed.
    Store(CatalogError),
}

impl ChainError {
    /// Returns the `MG-####` code of the error: `MG-0202` for a refused location
    /// (MG-REQ-0254.6), the code of the store error for [`ChainError::Store`], and `None`
    /// for the others, which the caller reports with its own code.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Location { .. } => Some(REFUSED_LOCATION),
            Self::Store(error) => error.code(),
            Self::Malformed { .. }
            | Self::Missing { .. }
            | Self::Changed { .. }
            | Self::NotCanonical { .. }
            | Self::BrokenLink { .. }
            | Self::Loop { .. } => None,
        }
    }
}

impl Told for ChainError {
    fn text(&self) -> Text {
        match self {
            Self::Malformed {
                manifest_id,
                reason,
            } => text!("catalog-malformed", manifest_id, reason),
            Self::Missing { manifest_id } => text!("catalog-missing", manifest_id),
            Self::Changed { manifest_id } => text!("catalog-changed", manifest_id),
            Self::NotCanonical { manifest_id } => text!("catalog-not-canonical", manifest_id),
            Self::BrokenLink { manifest_id } => text!("catalog-broken-link", manifest_id),
            Self::Loop { manifest_id } => text!("catalog-loop", manifest_id),
            Self::Location {
                manifest_id,
                pointer,
                error,
            } => text!("catalog-location", manifest_id, pointer, error),
            Self::Store(error) => error.text(),
        }
    }
}

displayed!(ChainError);

/// A manifest with its hash: its file bytes and its `hash`, and the members a publication
/// writes it with.
#[derive(Clone, Debug, PartialEq)]
pub struct Sealed {
    bytes: String,
    hash: String,
    manifest_id: ManifestId,
    previous_manifest_id: Option<ManifestId>,
    environment: String,
    schema_document_id: DocumentId,
    state_document_id: DocumentId,
}

impl Sealed {
    /// Its `manifest_id`.
    #[must_use]
    pub fn manifest_id(&self) -> &ManifestId {
        &self.manifest_id
    }

    /// Its `previous_manifest_id`, `None` for the first manifest of an environment.
    #[must_use]
    pub fn previous_manifest_id(&self) -> Option<&ManifestId> {
        self.previous_manifest_id.as_ref()
    }

    /// Its `environment`.
    #[must_use]
    pub fn environment(&self) -> &str {
        &self.environment
    }

    /// Its `schema_document_id`.
    #[must_use]
    pub fn schema_document_id(&self) -> &DocumentId {
        &self.schema_document_id
    }

    /// Its `state_document_id`.
    #[must_use]
    pub fn state_document_id(&self) -> &DocumentId {
        &self.state_document_id
    }

    /// The bytes of its file: the canonical JSON of the whole manifest (MG-REQ-0250.3).
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.as_bytes()
    }

    /// Its `hash`, `sha256:<hex>`.
    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }
}

/// Returns `sha256:` and the lowercase hexadecimal SHA-256 of the canonical JSON of
/// `manifest` without its `hash` member (MG-REQ-0250.1).
///
/// # Errors
///
/// Fails with [`ChainError::Malformed`] when `manifest` is not a JSON object.
pub fn manifest_hash(manifest: &Value) -> Result<String, ChainError> {
    let mut members = members(manifest)?.clone();
    members.remove(HASH);
    let text = canonical_json(&Value::Object(members));
    Ok(format!("sha256:{}", sha256_hex(text.as_bytes())))
}

/// Seals `manifest`: sets its `previous_hash` to `previous_hash`, the `hash` of the manifest
/// named by its `previous_manifest_id`, absent for the first manifest of an environment
/// (MG-REQ-0250.2, MG-REQ-0253.6), then its `hash`, validates it (MG-REQ-0253) and returns
/// its file bytes.
///
/// # Errors
///
/// Fails with [`ChainError::Location`] when a table or catalog location carries a
/// credential (MG-REQ-0254), with [`ChainError::BrokenLink`] when `previous_hash` is given
/// without a `previous_manifest_id` or the other way round, and with
/// [`ChainError::Malformed`] when the manifest does not validate against its schema or its
/// formats (MG-REQ-0253.8) or its DuckLake catalogs have no single snapshot
/// (MG-REQ-0258).
pub fn seal(
    mut manifest: MergusManifest,
    previous_hash: Option<&str>,
) -> Result<Sealed, ChainError> {
    let id = manifest.manifest_id.clone();
    if manifest.previous_manifest_id.is_some() != previous_hash.is_some() {
        return Err(ChainError::BrokenLink { manifest_id: id });
    }
    check_locations(&manifest)?;
    check_catalogs(&manifest).map_err(|error| ChainError::Malformed {
        manifest_id: id.clone(),
        reason: error.text(),
    })?;
    manifest.previous_hash = previous_hash.map(str::to_owned);
    manifest.hash = String::new();
    let invalid = |reason: Text| ChainError::Malformed {
        manifest_id: id.clone(),
        reason,
    };
    let value = serde_json::to_value(&manifest)
        .map_err(|error| invalid(Text::verbatim(error.to_string())))?;
    manifest.hash = manifest_hash(&value)?;
    let valid = validate_manifest(&manifest).map_err(|error| invalid(error.text()))?;
    let identifier = |text: &str, member: &str| {
        ManifestId::parse(text).ok_or_else(|| invalid(text!("catalog-not-an-identifier", member)))
    };
    let manifest_id = identifier(&manifest.manifest_id, ID)?;
    let previous_manifest_id = manifest
        .previous_manifest_id
        .as_deref()
        .map(|text| identifier(text, PREVIOUS_ID))
        .transpose()?;
    Ok(Sealed {
        bytes: canonical_json(valid.value()),
        hash: manifest.hash,
        manifest_id,
        previous_manifest_id,
        environment: manifest.environment,
        schema_document_id: manifest.schema_document_id,
        state_document_id: manifest.state_document_id,
    })
}

/// Checks the location of every table and catalog of `manifest` (MG-REQ-0254).
fn check_locations(manifest: &MergusManifest) -> Result<(), ChainError> {
    let tables = manifest
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (format!("/tables/{index}/location"), table.location.as_str()));
    let catalogs = manifest
        .catalogs
        .iter()
        .enumerate()
        .map(|(index, catalog)| {
            (
                format!("/catalogs/{index}/location"),
                catalog.location.as_str(),
            )
        });
    for (pointer, location) in tables.chain(catalogs) {
        check_location(location).map_err(|error| ChainError::Location {
            manifest_id: manifest.manifest_id.clone(),
            pointer,
            error,
        })?;
    }
    Ok(())
}

/// Verifies the chain that ends at the manifest `head`, back to the first manifest of its
/// environment, and returns how many manifests it holds.
///
/// Each manifest must be stored, its file must be its canonical JSON, its `hash` the hash
/// of its content, and its `previous_hash` the `hash` of the manifest its
/// `previous_manifest_id` names, or absent when that is absent.
///
/// # Errors
///
/// Fails with the [`ChainError`] of the first manifest, from `head` backwards, that breaks
/// the chain.
pub fn verify_chain(store: &CatalogStore<'_>, head: &ManifestId) -> Result<usize, ChainError> {
    let mut seen = BTreeSet::new();
    let mut next = Some(head.clone());
    // The `previous_hash` of the successor just read, and that successor.
    let mut expected: Option<(String, ManifestId)> = None;
    while let Some(id) = next {
        if !seen.insert(id.clone()) {
            return Err(ChainError::Loop {
                manifest_id: id.to_string(),
            });
        }
        let manifest = read(store, &id)?;
        let hash = string(&manifest, HASH, &id)?;
        if let Some((previous_hash, successor)) = &expected
            && *previous_hash != hash
        {
            return Err(ChainError::BrokenLink {
                manifest_id: successor.to_string(),
            });
        }
        next = previous_id(&manifest, &id)?;
        expected = match (&next, manifest.get(PREVIOUS_HASH)) {
            (None, None) => None,
            (Some(_), Some(Value::String(previous))) => Some((previous.clone(), id.clone())),
            _ => {
                return Err(ChainError::BrokenLink {
                    manifest_id: id.to_string(),
                });
            }
        };
    }
    Ok(seen.len())
}

/// Reads the manifest `id` and checks its file and its own hash.
fn read(store: &CatalogStore<'_>, id: &ManifestId) -> Result<Value, ChainError> {
    let bytes = store.read_manifest(id).map_err(|error| match error {
        CatalogError::NotFound { .. } => ChainError::Missing {
            manifest_id: id.to_string(),
        },
        error => ChainError::Store(error),
    })?;
    let manifest: Value = serde_json::from_slice(&bytes)
        .map_err(|error| malformed(id, text!("catalog-not-json", error = error.to_string())))?;
    if canonical_json(&manifest).as_bytes() != bytes.as_slice() {
        return Err(ChainError::NotCanonical {
            manifest_id: id.to_string(),
        });
    }
    if string(&manifest, ID, id)? != id.as_str() {
        return Err(malformed(id, text!("catalog-not-its-file-name")));
    }
    if string(&manifest, HASH, id)? != manifest_hash(&manifest)? {
        return Err(ChainError::Changed {
            manifest_id: id.to_string(),
        });
    }
    Ok(manifest)
}

/// The manifest named by `previous_manifest_id`, `None` when it is null.
fn previous_id(manifest: &Value, id: &ManifestId) -> Result<Option<ManifestId>, ChainError> {
    match manifest.get(PREVIOUS_ID) {
        None => Ok(None),
        Some(Value::String(text)) => ManifestId::parse(text)
            .map(Some)
            .ok_or_else(|| malformed(id, text!("catalog-previous-not-an-identifier"))),
        Some(_) => Err(malformed(id, text!("catalog-previous-not-a-string"))),
    }
}

fn string(manifest: &Value, member: &str, id: &ManifestId) -> Result<String, ChainError> {
    manifest
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(id, text!("catalog-not-a-string", member)))
}

fn members(manifest: &Value) -> Result<&Map<String, Value>, ChainError> {
    manifest.as_object().ok_or_else(|| ChainError::Malformed {
        manifest_id: String::new(),
        reason: text!("catalog-not-an-object"),
    })
}

fn malformed(id: &ManifestId, reason: Text) -> ChainError {
    ChainError::Malformed {
        manifest_id: id.to_string(),
        reason: reason,
    }
}
