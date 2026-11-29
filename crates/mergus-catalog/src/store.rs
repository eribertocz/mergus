//! The catalog store: documents and manifests, written once and atomically, never deleted.

use std::path::{Path, PathBuf};

use mergus_ports::{FileSystem, ObjectStore, PortError};

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout::{self, DocumentId, DocumentKind};

/// The directory of the catalog under the location of the gold (MG-REQ-0245.1).
const ROOT: &str = "catalog";

/// Where the catalog is stored.
enum Backend<'a> {
    /// A directory of a local file system.
    Files {
        fs: &'a dyn FileSystem,
        root: PathBuf,
    },
    /// A key prefix of an object store, ending with `/`.
    Objects {
        store: &'a dyn ObjectStore,
        root: String,
    },
}

/// The catalog documents and manifests of an environment, under its catalog root.
///
/// It writes each one once and atomically: a temporary file then a rename on a local file
/// system, one object write on an object store (MG-REQ-0246). It refuses to write an
/// identifier that is already stored (MG-REQ-0245), and offers no operation that deletes one
/// (MG-REQ-0257).
pub struct CatalogStore<'a> {
    backend: Backend<'a>,
}

impl<'a> CatalogStore<'a> {
    /// The catalog of the gold at the directory `gold` of the local file system `fs`: its
    /// root is `<gold>/catalog/`.
    #[must_use]
    pub fn local(fs: &'a dyn FileSystem, gold: &Path) -> Self {
        Self {
            backend: Backend::Files {
                fs,
                root: gold.join(ROOT),
            },
        }
    }

    /// The catalog of the gold at the key prefix `gold` of the object store `store`: its
    /// root is `<gold>/catalog/`, with one `/` between them.
    #[must_use]
    pub fn object(store: &'a dyn ObjectStore, gold: &str) -> Self {
        let gold = gold.trim_end_matches('/');
        let root = if gold.is_empty() {
            format!("{ROOT}/")
        } else {
            format!("{gold}/{ROOT}/")
        };
        Self {
            backend: Backend::Objects { store, root },
        }
    }

    /// Stores the catalog document `id` of kind `kind` (MG-REQ-0245.2).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::AlreadyExists`] when the document is already stored, which
    /// is left as it is, and with [`CatalogError::Port`] when the port fails.
    pub fn write_document(
        &self,
        kind: DocumentKind,
        id: &DocumentId,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        self.write(&layout::document(kind, id), bytes)
    }

    /// Returns the bytes of the catalog document `id` of kind `kind`.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::NotFound`] when it is not stored, and with
    /// [`CatalogError::Port`] when the port fails.
    pub fn read_document(
        &self,
        kind: DocumentKind,
        id: &DocumentId,
    ) -> Result<Vec<u8>, CatalogError> {
        self.read(&layout::document(kind, id))
    }

    /// Stores the manifest `id` at `manifests/<id>.json` (MG-REQ-0245.2).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::AlreadyExists`] when the manifest is already stored, which
    /// is left as it is, and with [`CatalogError::Port`] when the port fails.
    pub fn write_manifest(&self, id: &ManifestId, bytes: &[u8]) -> Result<(), CatalogError> {
        self.write(&layout::manifest(id), bytes)
    }

    /// Returns the bytes of the manifest `id`.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::NotFound`] when it is not stored, and with
    /// [`CatalogError::Port`] when the port fails.
    pub fn read_manifest(&self, id: &ManifestId) -> Result<Vec<u8>, CatalogError> {
        self.read(&layout::manifest(id))
    }

    fn read(&self, parts: &[String]) -> Result<Vec<u8>, CatalogError> {
        match &self.backend {
            Backend::Files { fs, root } => {
                let path = join(root, parts);
                fs.read(&path)
                    .map_err(|error| CatalogError::port(&shown(&path), error))
            }
            Backend::Objects { store, root } => {
                let key = format!("{root}{}", parts.join("/"));
                store
                    .get(&key)
                    .map_err(|error| CatalogError::port(&key, error))
            }
        }
    }

    fn write(&self, parts: &[String], bytes: &[u8]) -> Result<(), CatalogError> {
        match &self.backend {
            Backend::Files { fs, root } => write_file(*fs, &join(root, parts), bytes),
            Backend::Objects { store, root } => {
                write_object(*store, &format!("{root}{}", parts.join("/")), bytes)
            }
        }
    }
}

/// Writes a new file: its bytes into a temporary file of the same directory, then one
/// rename onto its path, so a reader never sees a part of it.
fn write_file(fs: &dyn FileSystem, path: &Path, bytes: &[u8]) -> Result<(), CatalogError> {
    let key = shown(path);
    let failed = |error: PortError| CatalogError::Port {
        key: key.clone(),
        source: error,
    };
    if fs.exists(path).map_err(failed)? {
        return Err(CatalogError::AlreadyExists { key });
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(failed(PortError::Failed(
            "the path has no file name".to_owned(),
        )));
    };
    fs.create_dir_all(parent).map_err(failed)?;
    let temporary = parent.join(format!(".{}.tmp", name.to_string_lossy()));
    fs.write(&temporary, bytes).map_err(failed)?;
    fs.rename(&temporary, path).map_err(failed)
}

/// Writes a new object with one put.
fn write_object(store: &dyn ObjectStore, key: &str, bytes: &[u8]) -> Result<(), CatalogError> {
    match store.get(key) {
        Ok(_) => Err(CatalogError::AlreadyExists {
            key: key.to_owned(),
        }),
        Err(PortError::NotFound(_)) => store
            .put(key, bytes)
            .map_err(|error| CatalogError::port(key, error)),
        Err(error) => Err(CatalogError::port(key, error)),
    }
}

fn join(root: &Path, parts: &[String]) -> PathBuf {
    parts
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}
