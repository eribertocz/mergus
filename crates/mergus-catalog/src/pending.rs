//! The pending records `envs/<environment>/pending/<run_id>.json`: the tables a publication
//! under way will commit, each written before its data commit under the lock
//! `<run_id>.lock`, and deleted when a pointer move publishes or restores them
//! (MG-REQ-0902.2, MG-REQ-0902.3). Each record carries the state version that wrote it
//! (MG-REQ-1541.1); one without it was written by 0.8.

use std::path::{Path, PathBuf};

use mergus_contracts::canonical_json;
use mergus_ports::{FileLock, PortError};
use serde_json::{Value, json};

use crate::encode::encode;
use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout;
use crate::state_version::{MEMBER, Rewrite, STATE_VERSION, check_version, version_member};
use crate::store::{Backend, CatalogStore, join, shown};

/// The extension of a record.
const RECORD: &str = ".json";

/// The extension of the lock of a record.
const LOCK: &str = ".lock";

/// The members of a pending record written by 0.8, before the state version.
const MEMBERS: [&str; 3] = ["manifest_id", "run_id", "tables"];

/// The pending record of a publication under way or failed (MG-REQ-0902.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The run that wrote it.
    pub run_id: String,
    /// The manifest the run builds on, `None` before the first publication.
    pub manifest_id: Option<ManifestId>,
    /// The physical names of the tables the run will commit, sorted, each once.
    pub tables: Vec<String>,
}

impl Pending {
    /// The record of the run `run_id`, building on `manifest_id`, that will commit `tables`,
    /// which it sorts and lists once each.
    #[must_use]
    pub fn new(
        run_id: &str,
        manifest_id: Option<&ManifestId>,
        tables: impl IntoIterator<Item = String>,
    ) -> Self {
        let mut tables: Vec<String> = tables.into_iter().collect();
        tables.sort();
        tables.dedup();
        Self {
            run_id: run_id.to_owned(),
            manifest_id: manifest_id.cloned(),
            tables,
        }
    }

    /// Its canonical JSON, with the state version of the binary (MG-REQ-1541.1).
    fn bytes(&self) -> Vec<u8> {
        let record = json!({
            "run_id": self.run_id,
            "manifest_id": self.manifest_id.as_ref().map(ManifestId::as_str),
            "tables": self.tables,
            MEMBER: STATE_VERSION,
        });
        canonical_json(&record).into_bytes()
    }

    /// The record `bytes`, stored at `key`, of the state version of the binary.
    fn parse(bytes: &[u8], key: &str) -> Result<Self, CatalogError> {
        let (record, found) = Self::parse_any(bytes, key)?;
        check_version(key, found)?;
        Ok(record)
    }

    /// The record `bytes`, stored at `key`, and the state version that wrote it: `0` when it
    /// has no `state_version` (MG-REQ-1552.1).
    fn parse_any(bytes: &[u8], key: &str) -> Result<(Self, u32), CatalogError> {
        let malformed = || CatalogError::MalformedPending {
            key: key.to_owned(),
        };
        let value: Value = serde_json::from_slice(bytes).map_err(|_| malformed())?;
        let members = value.as_object().ok_or_else(malformed)?;
        let version = match members.get(MEMBER) {
            Some(version) => version_member(version).ok_or_else(malformed)?,
            None => 0,
        };
        let expected = MEMBERS.len() + usize::from(version > 0);
        if members.len() != expected || !MEMBERS.iter().all(|m| members.contains_key(*m)) {
            return Err(malformed());
        }
        let run_id = members["run_id"].as_str().ok_or_else(malformed)?;
        let manifest_id = match &members["manifest_id"] {
            Value::Null => None,
            id => Some(
                id.as_str()
                    .and_then(ManifestId::parse)
                    .ok_or_else(malformed)?,
            ),
        };
        let tables = members["tables"]
            .as_array()
            .ok_or_else(malformed)?
            .iter()
            .map(|table| table.as_str().map(str::to_owned).ok_or_else(malformed))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((Self::new(run_id, manifest_id.as_ref(), tables), version))
    }
}

impl CatalogStore<'_> {
    /// Returns every pending record of `environment`, by `run_id`. A record deleted between
    /// the listing and its reading is left out.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedPending`] when a record is not a JSON object with
    /// exactly a `run_id`, a `manifest_id`, `tables` and a `state_version`, or the first three
    /// alone, with [`CatalogError::StateVersion`] when a record has another state version
    /// than the binary (MG-REQ-1541.2, MG-REQ-1541.3), and with [`CatalogError::Port`] when
    /// the port fails.
    pub fn pending(&self, environment: &str) -> Result<Vec<Pending>, CatalogError> {
        let keys = self.record_keys(environment)?;
        let mut records = Vec::new();
        for key in &keys {
            // A record deleted since the listing was published or restored by its run.
            if let Some(record) = self.read_record(key)? {
                records.push(record);
            }
        }
        records.sort_by(|a, b| a.run_id.cmp(&b.run_id));
        Ok(records)
    }

    /// The records of `environment` written by an older state version, each with the bytes
    /// that bring it to the state version of the binary (MG-REQ-1552.1).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedPending`] when a record is malformed, with
    /// [`CatalogError::StateVersion`] when one is newer than the binary, and with
    /// [`CatalogError::Port`] when the port fails.
    pub(crate) fn outdated_pending(&self, environment: &str) -> Result<Vec<Rewrite>, CatalogError> {
        let mut rewrites = Vec::new();
        for key in self.record_keys(environment)? {
            let Some(before) = self.get_raw(&key)? else {
                continue;
            };
            let (record, found) = Pending::parse_any(&before, &key)?;
            if found > STATE_VERSION {
                check_version(&key, found)?;
            }
            if found < STATE_VERSION {
                rewrites.push(Rewrite {
                    after: record.bytes(),
                    before: Some(before),
                    key,
                });
            }
        }
        Ok(rewrites)
    }

    /// The paths or keys of the records of `environment`, unread.
    fn record_keys(&self, environment: &str) -> Result<Vec<String>, CatalogError> {
        let parts = layout::pending(environment);
        let keys = match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &parts);
                match fs.list_dir(&directory) {
                    Ok(paths) => paths
                        .iter()
                        .filter(|p| is_record(p))
                        .map(|p| shown(p))
                        .collect(),
                    Err(PortError::NotFound(_)) => Vec::new(),
                    Err(error) => return Err(CatalogError::port(&shown(&directory), error)),
                }
            }
            Backend::Objects { store, root } => {
                let prefix = format!("{root}{}/", parts.join("/"));
                let keys = store
                    .list(&prefix)
                    .map_err(|error| CatalogError::port(&prefix, error))?;
                keys.into_iter()
                    .filter(|key| is_record(Path::new(key)))
                    .collect()
            }
        };
        Ok(keys)
    }

    /// Returns the pending record of `run_id`, `None` when there is none: its run published,
    /// or another run restored it.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedPending`] when the record is malformed, with
    /// [`CatalogError::StateVersion`] when it has another state version than the binary, and
    /// with [`CatalogError::Port`] when the port fails.
    pub fn read_pending(
        &self,
        environment: &str,
        run_id: &str,
    ) -> Result<Option<Pending>, CatalogError> {
        self.read_record(&self.record_key(environment, run_id))
    }

    /// Reads the record stored at `key`, `None` when there is none.
    fn read_record(&self, key: &str) -> Result<Option<Pending>, CatalogError> {
        let bytes = match &self.backend {
            Backend::Files { fs, .. } => fs.read(Path::new(key)),
            Backend::Objects { store, .. } => store.get(key),
        };
        match bytes {
            Ok(bytes) => Pending::parse(&bytes, key).map(Some),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(CatalogError::port(key, error)),
        }
    }

    /// Takes the lock of the record of `run_id` without waiting, `None` when another process
    /// holds it (MG-REQ-0902.3). The lock is released when the returned lock is dropped, or
    /// when the process ends. An object store has no lock: the result is always `None`.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails.
    pub fn lock_pending(
        &self,
        environment: &str,
        run_id: &str,
    ) -> Result<Option<FileLock>, CatalogError> {
        let Backend::Files { fs, root } = &self.backend else {
            return Ok(None);
        };
        let directory = join(root, &layout::pending(environment));
        let path = file(&directory, run_id, LOCK);
        let failed = |error| CatalogError::port(&shown(&path), error);
        fs.create_dir_all(&directory).map_err(failed)?;
        fs.lock(&path).map_err(failed)
    }

    /// Writes `record` as the pending record of its run, atomically (MG-REQ-0246): a
    /// temporary file of its own renamed onto it on a local file system, one object write on
    /// an object store.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails.
    pub fn write_pending(&self, environment: &str, record: &Pending) -> Result<(), CatalogError> {
        let bytes = record.bytes();
        match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &layout::pending(environment));
                let path = file(&directory, &record.run_id, RECORD);
                let failed = |error| CatalogError::port(&shown(&path), error);
                fs.create_dir_all(&directory).map_err(failed)?;
                let name = format!(".{}{RECORD}.tmp", encode(&record.run_id));
                let temporary = directory.join(name);
                fs.write(&temporary, &bytes).map_err(failed)?;
                fs.rename(&temporary, &path).map_err(failed)
            }
            Backend::Objects { store, .. } => {
                let key = self.record_key(environment, &record.run_id);
                store
                    .put(&key, &bytes)
                    .map_err(|error| CatalogError::port(&key, error))
            }
        }
    }

    /// Deletes the pending record of `run_id`, when there is one; its lock file stays.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails.
    pub fn remove_pending(&self, environment: &str, run_id: &str) -> Result<(), CatalogError> {
        let key = self.record_key(environment, run_id);
        let removed = match &self.backend {
            Backend::Files { fs, .. } => fs.remove_file(Path::new(&key)),
            Backend::Objects { store, .. } => store.delete(&key),
        };
        match removed {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(CatalogError::port(&key, error)),
        }
    }

    /// The path or key of the record of `run_id`.
    fn record_key(&self, environment: &str, run_id: &str) -> String {
        let parts = layout::pending(environment);
        match &self.backend {
            Backend::Files { root, .. } => shown(&file(&join(root, &parts), run_id, RECORD)),
            Backend::Objects { root, .. } => {
                format!("{root}{}/{}{RECORD}", parts.join("/"), encode(run_id))
            }
        }
    }
}

/// The file `<run_id><extension>` in `directory`.
fn file(directory: &Path, run_id: &str, extension: &str) -> PathBuf {
    directory.join(format!("{}{extension}", encode(run_id)))
}

/// Whether `path` names a record: not a working file starting with `.`, nor a lock.
fn is_record(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| !name.starts_with('.') && name.ends_with(RECORD))
}
