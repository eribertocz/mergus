//! The state version (MG-REQ-1541): the version of the state format, separate from the
//! version of Mergus. A file `state_version` holding `{"state_version": <n>}` carries it at
//! the catalog root and in `.mergus/`, and each pending record carries it in its member
//! `state_version` (MG-REQ-1541.1). State without a marker is of the version `0`. State of any
//! other version than [`STATE_VERSION`] is refused and left as it is (MG-REQ-1546.2).

use std::path::Path;

use mergus_contracts::canonical_json;
use mergus_ports::{FileSystem, PortError};
use serde_json::{Value, json};

use crate::error::CatalogError;
use crate::layout;
use crate::store::{Backend, CatalogStore, join, shown};

pub use mergus_contracts::names::STATE_VERSION;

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
/// Fails with [`CatalogError::StateVersion`] when it is not (MG-REQ-1541.2,
/// MG-REQ-1541.3).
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
    /// marker, [`StateFound::Fresh`] when it holds nothing else.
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
        // has its marker now.
        Ok(StateFound::Version(self.marked()?.unwrap_or(0)))
    }

    /// The version of the marker of the catalog root, `None` when it has none.
    fn marked(&self) -> Result<Option<u32>, CatalogError> {
        let key = self.marker_key();
        let read = match &self.backend {
            Backend::Files { fs, .. } => fs.read(Path::new(&key)),
            Backend::Objects { store, .. } => store.get(&key),
        };
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(PortError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(CatalogError::port(&key, error)),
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
                Backend::Objects { store, .. } => {
                    let key = self.marker_key();
                    store
                        .put(&key, &marker(STATE_VERSION))
                        .map_err(|error| CatalogError::port(&key, error))
                }
            },
            found => found.check(&self.root()),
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
