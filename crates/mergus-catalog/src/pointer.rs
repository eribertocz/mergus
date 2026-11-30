//! The pointer `envs/<environment>/latest` and the publication that moves it
//! (MG-REQ-0247, MG-REQ-0248).

use std::path::Path;

use mergus_contracts::canonical_json;
use mergus_ports::{FileSystem, ObjectStore, PortError, Timestamp};
use serde_json::{Value, json};

use crate::chain::Sealed;
use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout::{self, DocumentKind};
use crate::store::{Backend, CatalogStore, join, shown};
use crate::time::rfc3339;

/// The lock a local file system holds while the pointer of an environment moves, next to it.
const LOCK: &str = ".latest.lock";

/// The temporary file a local file system writes the new pointer into, next to it.
const TEMPORARY: &str = ".latest.tmp";

/// One publication: the catalog documents and the sealed manifest it writes, and the time
/// its pointer moves.
#[derive(Clone, Copy, Debug)]
pub struct Publication<'p> {
    /// The new `catalog_schema`, stored under the manifest's `schema_document_id`, when the
    /// structure changed; `None` when it did not, and the manifest names a stored one.
    pub schema: Option<&'p [u8]>,
    /// The `catalog_state`, stored under the manifest's `state_document_id`.
    pub state: &'p [u8],
    /// The manifest.
    pub manifest: &'p Sealed,
    /// The `moved_at` of the pointer.
    pub moved_at: Timestamp,
}

impl CatalogStore<'_> {
    /// Returns the manifest the pointer of `environment` names, `None` when it has none.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedPointer`] when the pointer is not a JSON object
    /// with a `manifest_id`, and with [`CatalogError::Port`] when the port fails.
    pub fn latest(&self, environment: &str) -> Result<Option<ManifestId>, CatalogError> {
        Ok(self.read_pointer(environment)?.map(|(_, id)| id))
    }

    /// Publishes `publication`: writes, in this order, the new `catalog_schema` if there is
    /// one, the `catalog_state`, the manifest, and last moves the pointer of the manifest's
    /// environment to it (MG-REQ-0247). The pointer moves by compare-and-swap against the
    /// manifest's `previous_manifest_id` (MG-REQ-0248): with a lock taken around the check and
    /// the rename on a local file system, with a put-if-match on an object store.
    ///
    /// The pointer is checked before anything is written too, so a publication that already
    /// lost writes nothing.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Conflict`] when the pointer does not name the
    /// `previous_manifest_id`, or another publication moves it first: the pointer is left
    /// as the other one moved it. Fails with the errors of the store when a document cannot
    /// be written, before the pointer moves.
    pub fn publish(&self, publication: &Publication<'_>) -> Result<(), CatalogError> {
        let manifest = publication.manifest;
        let environment = manifest.environment();
        if self.latest(environment)?.as_ref() != manifest.previous_manifest_id() {
            return Err(conflict(environment));
        }
        if let Some(schema) = publication.schema {
            self.write_document(DocumentKind::Schema, manifest.schema_document_id(), schema)?;
        }
        self.write_document(
            DocumentKind::State,
            manifest.state_document_id(),
            publication.state,
        )?;
        self.write_manifest(manifest.manifest_id(), manifest.bytes())?;
        let pointer = json!({
            "manifest_id": manifest.manifest_id().as_str(),
            "moved_at": rfc3339(publication.moved_at),
        });
        self.swap_pointer(
            environment,
            manifest.previous_manifest_id(),
            canonical_json(&pointer).as_bytes(),
        )
    }

    /// Replaces the pointer of `environment` with `bytes` when it names `expected`.
    fn swap_pointer(
        &self,
        environment: &str,
        expected: Option<&ManifestId>,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &layout::environment(environment));
                swap_file(*fs, &directory, environment, expected, bytes)
            }
            Backend::Objects { store, root } => {
                let key = object_key(root, environment);
                let current = get(*store, &key)?;
                if parse(current.as_deref(), &key)?.as_ref() != expected {
                    return Err(conflict(environment));
                }
                store
                    .put_if(&key, bytes, current.as_deref())
                    .map_err(|error| match error {
                        PortError::Conflict(_) => conflict(environment),
                        error => CatalogError::port(&key, error),
                    })
            }
        }
    }

    /// Returns the bytes of the pointer of `environment` and the manifest it names.
    fn read_pointer(
        &self,
        environment: &str,
    ) -> Result<Option<(Vec<u8>, ManifestId)>, CatalogError> {
        let (bytes, key) = match &self.backend {
            Backend::Files { fs, root } => {
                let path = join(root, &layout::environment(environment)).join(layout::latest());
                (read_file(*fs, &path)?, shown(&path))
            }
            Backend::Objects { store, root } => {
                let key = object_key(root, environment);
                (get(*store, &key)?, key)
            }
        };
        let id = parse(bytes.as_deref(), &key)?;
        Ok(bytes.zip(id))
    }
}

/// The compare-and-swap of the pointer file in `directory`: under the lock of the pointer,
/// it checks the manifest the pointer names, writes a temporary file and renames it onto the
/// pointer. The operating system releases the lock if the process dies.
fn swap_file(
    fs: &dyn FileSystem,
    directory: &Path,
    environment: &str,
    expected: Option<&ManifestId>,
    bytes: &[u8],
) -> Result<(), CatalogError> {
    let path = directory.join(layout::latest());
    let key = shown(&path);
    let failed = |error: PortError| CatalogError::port(&key, error);
    fs.create_dir_all(directory).map_err(failed)?;
    let Some(_held) = fs.lock(&directory.join(LOCK)).map_err(failed)? else {
        return Err(conflict(environment));
    };
    let current = read_file(fs, &path)?;
    if parse(current.as_deref(), &key)?.as_ref() != expected {
        return Err(conflict(environment));
    }
    let temporary = directory.join(TEMPORARY);
    fs.write(&temporary, bytes).map_err(failed)?;
    fs.rename(&temporary, &path).map_err(failed)
}

fn read_file(fs: &dyn FileSystem, path: &Path) -> Result<Option<Vec<u8>>, CatalogError> {
    match fs.read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(PortError::NotFound(_)) => Ok(None),
        Err(error) => Err(CatalogError::port(&shown(path), error)),
    }
}

fn get(store: &dyn ObjectStore, key: &str) -> Result<Option<Vec<u8>>, CatalogError> {
    match store.get(key) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(PortError::NotFound(_)) => Ok(None),
        Err(error) => Err(CatalogError::port(key, error)),
    }
}

fn object_key(root: &str, environment: &str) -> String {
    format!(
        "{root}{}/{}",
        layout::environment(environment).join("/"),
        layout::latest()
    )
}

/// The manifest the pointer `bytes` names, `None` when there is no pointer.
fn parse(bytes: Option<&[u8]>, key: &str) -> Result<Option<ManifestId>, CatalogError> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .as_ref()
        .and_then(|pointer| pointer.get("manifest_id"))
        .and_then(Value::as_str)
        .and_then(ManifestId::parse)
        .map(Some)
        .ok_or_else(|| CatalogError::MalformedPointer {
            key: key.to_owned(),
        })
}

fn conflict(environment: &str) -> CatalogError {
    CatalogError::Conflict {
        environment: environment.to_owned(),
    }
}
