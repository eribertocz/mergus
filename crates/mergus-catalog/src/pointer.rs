//! The pointer `envs/<environment>/latest` and the publication that moves it
//! (MG-REQ-0247, MG-REQ-0248).

use std::path::Path;
use std::time::Duration;

use mergus_contracts::time::is_rfc3339_millis;
use mergus_contracts::{MANIFEST_POINTER_SCHEMA, canonical_json, check_against};
use mergus_ports::{Clock, FileLock, FileSystem, ObjectStore, PortError, Timestamp};
use serde_json::{Value, json};

use crate::chain::Sealed;
use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout::{self, DocumentId, DocumentKind};
use crate::store::{Backend, CatalogStore, join, shown};
use crate::time::rfc3339;

/// The lock a local file system holds while the pointer of an environment moves, next to it.
const LOCK: &str = ".latest.lock";

/// The temporary file a local file system writes the new pointer into, next to it.
const TEMPORARY: &str = ".latest.tmp";

/// How many times a local file system tries the lock of the pointer before it gives up.
const LOCK_ATTEMPTS: u32 = 200;

/// How long it waits between two tries of the lock.
const LOCK_PAUSE: Duration = Duration::from_millis(10);

/// One publication: the catalog documents and the sealed manifest it writes, and the time
/// its pointer moves.
#[derive(Clone, Copy)]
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
    /// The clock that waits between two tries of a pointer lock another writer holds.
    pub clock: &'p dyn Clock,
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
    /// lost writes nothing. What a command that stopped before the pointer moved had written of
    /// the same publication is kept, and one whose pointer moved is done (MG-REQ-0906.4).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Conflict`] when the pointer does not name the
    /// `previous_manifest_id`, another publication moves it first, or another writer holds
    /// the lock of the pointer for longer than this one waits: the pointer is left as the
    /// other one moved it. Fails with the errors of the store when a document cannot be
    /// written, before the pointer moves, or when the swap fails and the pointer, read again,
    /// does not name the manifest; a swap that fails after the pointer moved to the manifest
    /// is a success (MG-REQ-0147).
    pub fn publish(&self, publication: &Publication<'_>) -> Result<(), CatalogError> {
        let manifest = publication.manifest;
        let environment = manifest.environment();
        let latest = self.latest(environment)?;
        if latest.as_ref() == Some(manifest.manifest_id()) {
            return Ok(());
        }
        if latest.as_ref() != manifest.previous_manifest_id() {
            return Err(conflict(environment));
        }
        match publication.schema {
            Some(schema) => {
                self.keep_document(DocumentKind::Schema, manifest.schema_document_id(), schema)?;
            }
            None => {
                self.read_document(DocumentKind::Schema, manifest.schema_document_id())?;
            }
        }
        self.keep_document(
            DocumentKind::State,
            manifest.state_document_id(),
            publication.state,
        )?;
        self.keep_manifest(manifest)?;
        let pointer = json!({
            "manifest_id": manifest.manifest_id().as_str(),
            "moved_at": rfc3339(publication.moved_at),
        });
        let swapped = self.swap_pointer(
            publication.clock,
            environment,
            manifest.previous_manifest_id(),
            canonical_json(&pointer).as_bytes(),
        );
        match swapped {
            Err(error @ CatalogError::Port { .. }) => {
                self.moved_anyway(environment, manifest, error)
            }
            swapped => swapped,
        }
    }

    /// Settles a swap that failed in its port: the pointer may have moved before the port
    /// reported the error, as when the flush of the directory after the rename fails. The
    /// pointer is read again, and the publication succeeded when it names `manifest`.
    fn moved_anyway(
        &self,
        environment: &str,
        manifest: &Sealed,
        error: CatalogError,
    ) -> Result<(), CatalogError> {
        match self.latest(environment) {
            Ok(Some(latest)) if &latest == manifest.manifest_id() => Ok(()),
            _ => Err(error),
        }
    }

    /// Stores the document `id` of kind `kind`, or keeps the stored one when it holds the
    /// same bytes: a publication that wrote no gold table keeps the previous snapshot, so its
    /// documents are already stored (MG-REQ-0258.2).
    fn keep_document(
        &self,
        kind: DocumentKind,
        id: &DocumentId,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        match self.write_document(kind, id, bytes) {
            Err(error @ CatalogError::AlreadyExists { .. }) => {
                if self.read_document(kind, id)? == bytes {
                    Ok(())
                } else {
                    Err(error)
                }
            }
            written => written,
        }
    }

    /// Stores `manifest`, or keeps the stored one when it holds the same bytes.
    fn keep_manifest(&self, manifest: &Sealed) -> Result<(), CatalogError> {
        let id = manifest.manifest_id();
        match self.write_manifest(id, manifest.bytes()) {
            Err(error @ CatalogError::AlreadyExists { .. }) => {
                if self.read_manifest(id)? == manifest.bytes() {
                    Ok(())
                } else {
                    Err(error)
                }
            }
            written => written,
        }
    }

    /// Replaces the pointer of `environment` with `bytes` when it names `expected`.
    pub(crate) fn swap_pointer(
        &self,
        clock: &dyn Clock,
        environment: &str,
        expected: Option<&ManifestId>,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &layout::environment(environment));
                swap_file(*fs, clock, &directory, environment, expected, bytes)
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
/// pointer (MG-REQ-0248.2). A lock held by another writer is tried again for about two
/// seconds; the operating system releases it if that writer dies. A lock still held after
/// that is a conflict: another writer is publishing the environment (MG-REQ-0147).
fn swap_file(
    fs: &dyn FileSystem,
    clock: &dyn Clock,
    directory: &Path,
    environment: &str,
    expected: Option<&ManifestId>,
    bytes: &[u8],
) -> Result<(), CatalogError> {
    let path = directory.join(layout::latest());
    let key = shown(&path);
    let failed = |error: PortError| CatalogError::port(&key, error);
    fs.create_dir_all(directory).map_err(failed)?;
    let Some(_held) = lock(fs, clock, &directory.join(LOCK)).map_err(failed)? else {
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

/// Takes the lock `path`, trying again while another holder has it; `None` when it stays
/// held by another writer.
pub(crate) fn lock(
    fs: &dyn FileSystem,
    clock: &dyn Clock,
    path: &Path,
) -> Result<Option<FileLock>, PortError> {
    for attempt in 0..LOCK_ATTEMPTS {
        if let Some(held) = fs.lock(path)? {
            return Ok(Some(held));
        }
        if attempt + 1 < LOCK_ATTEMPTS {
            clock.sleep(LOCK_PAUSE);
        }
    }
    Ok(None)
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

/// The manifest the pointer `bytes` names, `None` when there is no pointer. A pointer
/// validates against [`MANIFEST_POINTER_SCHEMA`], its `manifest_id` is an identifier and its
/// `moved_at` a time of MG-REQ-0253.8 (MG-REQ-0253.4).
fn parse(bytes: Option<&[u8]>, key: &str) -> Result<Option<ManifestId>, CatalogError> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let pointer = serde_json::from_slice::<Value>(bytes).ok();
    let valid = pointer.as_ref().filter(|pointer| {
        check_against(MANIFEST_POINTER_SCHEMA, pointer)
            .is_ok_and(|violations| violations.is_empty())
            && pointer
                .get("moved_at")
                .and_then(Value::as_str)
                .is_some_and(is_rfc3339_millis)
    });
    valid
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
