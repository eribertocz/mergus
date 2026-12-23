//! The state version (MG-REQ-1541): the version of the state format, separate from the
//! version of Mergus. A file `state_version` holding `{"state_version": <n>}` carries it at
//! the catalog root and in `.mergus/`, and each pending record carries it in its member
//! `state_version` (MG-REQ-1541.1). State without a marker was written by 0.8: version `0`
//! (MG-REQ-1552.1).

use std::path::{Path, PathBuf};

use mergus_contracts::canonical_json;
use mergus_ports::{FileSystem, PortError};
use serde_json::{Value, json};

use crate::error::CatalogError;
use crate::layout;
use crate::store::{Backend, CatalogStore, join, shown};

/// The state version this binary reads and writes (MG-REQ-1541.1).
pub const STATE_VERSION: u32 = 1;

/// The name of the file that carries the state version of a state root (MG-REQ-1541.1).
pub const STATE_FILE: &str = "state_version";

/// The member of a marker and of a pending record that holds the state version.
pub(crate) const MEMBER: &str = "state_version";

/// The state version found at a state root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateFound {
    /// The root holds no state yet: its first write marks it with [`STATE_VERSION`].
    Fresh,
    /// The root holds state of this version: `0` when it holds state and no marker.
    Version(u32),
}

impl StateFound {
    /// Checks that the state found at `key` is fresh or of [`STATE_VERSION`].
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::StateVersion`] when the state has another version.
    pub fn check(self, key: &str) -> Result<(), CatalogError> {
        match self {
            Self::Fresh => Ok(()),
            Self::Version(found) => check_version(key, found),
        }
    }
}

/// Checks that `found`, the state version of the state at `key`, is [`STATE_VERSION`].
///
/// # Errors
///
/// Fails with [`CatalogError::StateVersion`] when it is not: older state needs
/// `mergus migrate` (MG-REQ-1541.2), newer state needs a newer binary (MG-REQ-1541.3).
pub fn check_version(key: &str, found: u32) -> Result<(), CatalogError> {
    if found == STATE_VERSION {
        Ok(())
    } else {
        Err(CatalogError::StateVersion {
            key: key.to_owned(),
            found,
            binary: STATE_VERSION,
        })
    }
}

/// The bytes of the marker of `version`: `{"state_version":<version>}`.
#[must_use]
pub fn marker(version: u32) -> Vec<u8> {
    canonical_json(&json!({ MEMBER: version })).into_bytes()
}

/// The version of the marker `bytes`, `None` when it is not a JSON object with exactly a
/// positive integer `state_version`.
#[must_use]
pub fn parse_marker(bytes: &[u8]) -> Option<u32> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let members = value.as_object().filter(|members| members.len() == 1)?;
    version_member(members.get(MEMBER)?)
}

/// The positive state version `value` holds, `None` when it holds none.
pub(crate) fn version_member(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .filter(|version| *version > 0)
        .and_then(|version| u32::try_from(version).ok())
}

/// The version of the marker in the local directory `dir`, `None` when it has none.
///
/// # Errors
///
/// Fails with [`CatalogError::MalformedStateVersion`] when the marker is malformed, and
/// with [`CatalogError::Port`] when it cannot be read.
pub fn read_marker(files: &dyn FileSystem, dir: &Path) -> Result<Option<u32>, CatalogError> {
    let path = dir.join(STATE_FILE);
    match files.read(&path) {
        Ok(bytes) => parse_marker(&bytes)
            .map(Some)
            .ok_or_else(|| CatalogError::MalformedStateVersion { key: shown(&path) }),
        Err(PortError::NotFound(_)) => Ok(None),
        Err(error) => Err(CatalogError::port(&shown(&path), error)),
    }
}

/// Writes the marker of `version` in the local directory `dir`, atomically: a temporary file
/// of its own renamed onto it.
///
/// # Errors
///
/// Fails with [`CatalogError::Port`] when it cannot be written.
pub fn write_marker(files: &dyn FileSystem, dir: &Path, version: u32) -> Result<(), CatalogError> {
    replace_file(files, &dir.join(STATE_FILE), &marker(version))
}

/// Creates the marker of [`STATE_VERSION`] in the local directory `dir`, which held no state.
/// Commands that start together in a new project each create it: the first one does, and the
/// marker the others find is theirs too (MG-REQ-1541.1).
///
/// # Errors
///
/// Fails with [`CatalogError::Port`] when it cannot be written.
pub fn create_marker(files: &dyn FileSystem, dir: &Path) -> Result<(), CatalogError> {
    let path = dir.join(STATE_FILE);
    files
        .create_dir_all(dir)
        .and_then(|()| files.write_new(&path, &marker(STATE_VERSION)))
        .or_else(existing)
        .map_err(|error| CatalogError::port(&shown(&path), error))
}

/// Success when `error` says that the marker another command created is there.
fn existing(error: PortError) -> Result<(), PortError> {
    match error {
        PortError::Conflict(_) => Ok(()),
        error => Err(error),
    }
}

/// Writes `bytes` at `path` with a temporary file of its own renamed onto it.
fn replace_file(files: &dyn FileSystem, path: &Path, bytes: &[u8]) -> Result<(), CatalogError> {
    let failed = |error| CatalogError::port(&shown(path), error);
    let directory = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    files.create_dir_all(&directory).map_err(failed)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = directory.join(format!(".{name}.tmp"));
    files.write(&temporary, bytes).map_err(failed)?;
    files.rename(&temporary, path).map_err(failed)
}

/// One file a migration rewrites or creates: its path or key, its bytes before, `None` when
/// the migration creates it, and its bytes after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewrite {
    /// The path or key, as the store shows it.
    pub key: String,
    /// The bytes before, `None` when the file is created.
    pub before: Option<Vec<u8>>,
    /// The bytes after.
    pub after: Vec<u8>,
}

impl CatalogStore<'_> {
    /// The path or key of the catalog root.
    #[must_use]
    pub fn root(&self) -> String {
        match &self.backend {
            Backend::Files { root, .. } => shown(root),
            Backend::Objects { root, .. } => root.clone(),
        }
    }

    /// The state version of the catalog root: its marker's, `0` when it holds state and no
    /// marker, [`StateFound::Fresh`] when it holds nothing else (MG-REQ-1552.1).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedStateVersion`] when the marker is malformed, and
    /// with [`CatalogError::Port`] when the port fails.
    pub fn state_version(&self) -> Result<StateFound, CatalogError> {
        if let Some(version) = self.marked()? {
            return Ok(StateFound::Version(version));
        }
        if !self.holds_state()? {
            return Ok(StateFound::Fresh);
        }
        // The marker comes before any state: state another command wrote since the first look
        // has its marker now, and state without one is of 0.8.
        Ok(StateFound::Version(self.marked()?.unwrap_or(0)))
    }

    /// The version of the marker of the catalog root, `None` when it has none.
    fn marked(&self) -> Result<Option<u32>, CatalogError> {
        let key = self.marker_key();
        let Some(bytes) = self.get_raw(&key)? else {
            return Ok(None);
        };
        parse_marker(&bytes)
            .map(Some)
            .ok_or(CatalogError::MalformedStateVersion { key })
    }

    /// Checks that the catalog root is fresh or of [`STATE_VERSION`] (MG-REQ-1541.2,
    /// MG-REQ-1541.3).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::StateVersion`] when it has another version, and as
    /// [`CatalogStore::state_version`].
    pub fn check_state(&self) -> Result<(), CatalogError> {
        self.state_version()?.check(&self.root())
    }

    /// Checks the catalog root, and writes its marker when it is fresh: before the first
    /// write of a command to it.
    ///
    /// # Errors
    ///
    /// As [`CatalogStore::check_state`], and fails with [`CatalogError::Port`] when the
    /// marker cannot be written.
    pub fn mark_state(&self) -> Result<(), CatalogError> {
        match self.state_version()? {
            StateFound::Fresh => match &self.backend {
                Backend::Files { fs, root } => create_marker(*fs, root),
                Backend::Objects { .. } => self.put_raw(&self.marker_key(), &marker(STATE_VERSION)),
            },
            found => found.check(&self.root()),
        }
    }

    /// The files that bring the catalog root to [`STATE_VERSION`], with the pending records
    /// of `environments`, the marker last; none when the root is fresh or already of this
    /// version (MG-REQ-1552.1). Manifests are never rewritten (MG-REQ-0245).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::StateVersion`] when the root is newer than this binary,
    /// with [`CatalogError::MalformedPending`] when a record is malformed, and as
    /// [`CatalogStore::state_version`].
    pub fn migration(&self, environments: &[String]) -> Result<Vec<Rewrite>, CatalogError> {
        let found = match self.state_version()? {
            StateFound::Fresh => return Ok(Vec::new()),
            StateFound::Version(found) if found == STATE_VERSION => return Ok(Vec::new()),
            StateFound::Version(found) if found > STATE_VERSION => {
                return check_version(&self.root(), found).map(|()| Vec::new());
            }
            StateFound::Version(found) => found,
        };
        let mut rewrites = Vec::new();
        for environment in environments {
            rewrites.extend(self.outdated_pending(environment)?);
        }
        let key = self.marker_key();
        let before = (found > 0)
            .then(|| self.get_raw(&key))
            .transpose()?
            .flatten();
        rewrites.push(Rewrite {
            key,
            before,
            after: marker(STATE_VERSION),
        });
        Ok(rewrites)
    }

    /// The bytes at `key`, a path or key of this store, `None` when there are none.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails.
    pub fn get_raw(&self, key: &str) -> Result<Option<Vec<u8>>, CatalogError> {
        let bytes = match &self.backend {
            Backend::Files { fs, .. } => fs.read(Path::new(key)),
            Backend::Objects { store, .. } => store.get(key),
        };
        match bytes {
            Ok(bytes) => Ok(Some(bytes)),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(CatalogError::port(key, error)),
        }
    }

    /// Writes `bytes` at `key`, a path or key of this store, atomically: for a migration and
    /// its rollback (MG-REQ-1553).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails.
    pub fn put_raw(&self, key: &str, bytes: &[u8]) -> Result<(), CatalogError> {
        match &self.backend {
            Backend::Files { fs, .. } => replace_file(*fs, Path::new(key), bytes),
            Backend::Objects { store, .. } => store
                .put(key, bytes)
                .map_err(|error| CatalogError::port(key, error)),
        }
    }

    /// Removes the file at `key`, a path or key of this store, when there is one: for the
    /// rollback of a migration (MG-REQ-1553.3).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails.
    pub fn remove_raw(&self, key: &str) -> Result<(), CatalogError> {
        let removed = match &self.backend {
            Backend::Files { fs, .. } => fs.remove_file(Path::new(key)),
            Backend::Objects { store, .. } => store.delete(key),
        };
        match removed {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(CatalogError::port(key, error)),
        }
    }

    /// The path or key of the marker of the catalog root.
    fn marker_key(&self) -> String {
        let parts = layout::state_version();
        match &self.backend {
            Backend::Files { root, .. } => shown(&join(root, &parts)),
            Backend::Objects { root, .. } => format!("{root}{}", parts.join("/")),
        }
    }

    /// Whether the catalog root holds anything but its marker and working files.
    fn holds_state(&self) -> Result<bool, CatalogError> {
        let marker = self.marker_key();
        match &self.backend {
            Backend::Files { fs, root } => match fs.list_dir(root) {
                Ok(paths) => Ok(paths.iter().any(|path| {
                    let name = path.file_name().map(|name| name.to_string_lossy());
                    shown(path) != marker && !name.is_some_and(|name| name.starts_with('.'))
                })),
                Err(PortError::NotFound(_)) => Ok(false),
                Err(error) => Err(CatalogError::port(&shown(root), error)),
            },
            Backend::Objects { store, root } => store
                .list(root)
                .map(|keys| keys.iter().any(|key| *key != marker))
                .map_err(|error| CatalogError::port(root, error)),
        }
    }
}
