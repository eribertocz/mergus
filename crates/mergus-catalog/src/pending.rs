//! The pending record `envs/<environment>/pending`: the tables a publication under way will
//! commit, written before its data commit and deleted when its pointer moves
//! (MG-REQ-0902.2).

use mergus_contracts::canonical_json;
use mergus_ports::{Clock, PortError};
use serde_json::{Value, json};

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout;
use crate::pointer::lock;
use crate::store::{Backend, CatalogStore, join, shown};

/// The temporary file a local file system writes the record into, next to it
/// (MG-REQ-0246.1).
const TEMPORARY: &str = ".pending.tmp";

/// The lock a local file system holds while it writes the record, next to it
/// (MG-REQ-0246.1), so that two runs never share the temporary file.
const LOCK: &str = ".pending.lock";

/// The members of a pending record.
const MEMBERS: [&str; 3] = ["manifest_id", "run_id", "tables"];

/// The pending record of a publication under way (MG-REQ-0902.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The run that wrote it.
    pub run_id: String,
    /// The manifest the run builds on, `None` before the first publication.
    pub manifest_id: Option<ManifestId>,
    /// The physical names of the gold tables the run will commit, sorted, each once.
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

    /// Its canonical JSON.
    fn bytes(&self) -> Vec<u8> {
        let record = json!({
            "run_id": self.run_id,
            "manifest_id": self.manifest_id.as_ref().map(ManifestId::as_str),
            "tables": self.tables,
        });
        canonical_json(&record).into_bytes()
    }

    /// The record `bytes`, stored at `key`.
    fn parse(bytes: &[u8], key: &str) -> Result<Self, CatalogError> {
        let malformed = || CatalogError::MalformedPending {
            key: key.to_owned(),
        };
        let value: Value = serde_json::from_slice(bytes).map_err(|_| malformed())?;
        let members = value.as_object().ok_or_else(malformed)?;
        if members.len() != MEMBERS.len() || !MEMBERS.iter().all(|m| members.contains_key(*m)) {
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
        Ok(Self::new(run_id, manifest_id.as_ref(), tables))
    }
}

impl CatalogStore<'_> {
    /// Returns the pending record of `environment`, `None` when there is none.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedPending`] when the record is not a JSON object
    /// with exactly a `run_id`, a `manifest_id` and `tables`, and with [`CatalogError::Port`]
    /// when the port fails.
    pub fn pending(&self, environment: &str) -> Result<Option<Pending>, CatalogError> {
        let key = self.pending_key(environment);
        let bytes = match &self.backend {
            Backend::Files { fs, root } => fs.read(&pending_path(root, environment)),
            Backend::Objects { store, .. } => store.get(&key),
        };
        match bytes {
            Ok(bytes) => Pending::parse(&bytes, &key).map(Some),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(CatalogError::port(&key, error)),
        }
    }

    /// Writes `record` as the pending record of `environment`, atomically, replacing the one
    /// stored (MG-REQ-0246): on a local file system, a temporary file renamed onto it under a
    /// lock, which `clock` paces the tries of while another writer holds it; one object write
    /// on an object store.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Port`] when the port fails or the lock stays held.
    pub fn write_pending(
        &self,
        clock: &dyn Clock,
        environment: &str,
        record: &Pending,
    ) -> Result<(), CatalogError> {
        let key = self.pending_key(environment);
        let failed = |error: PortError| CatalogError::port(&key, error);
        let bytes = record.bytes();
        match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &layout::environment(environment));
                fs.create_dir_all(&directory).map_err(failed)?;
                let _held = lock(*fs, clock, &directory.join(LOCK)).map_err(failed)?;
                let temporary = directory.join(TEMPORARY);
                fs.write(&temporary, &bytes).map_err(failed)?;
                fs.rename(&temporary, &directory.join(layout::pending()))
                    .map_err(failed)
            }
            Backend::Objects { store, .. } => store.put(&key, &bytes).map_err(failed),
        }
    }

    /// Deletes the pending record of `environment`, when there is one.
    pub(crate) fn remove_pending(&self, environment: &str) -> Result<(), CatalogError> {
        let key = self.pending_key(environment);
        let removed = match &self.backend {
            Backend::Files { fs, root } => fs.remove_file(&pending_path(root, environment)),
            Backend::Objects { store, .. } => store.delete(&key),
        };
        match removed {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(CatalogError::port(&key, error)),
        }
    }

    /// The path or key of the pending record of `environment`.
    fn pending_key(&self, environment: &str) -> String {
        match &self.backend {
            Backend::Files { root, .. } => shown(&pending_path(root, environment)),
            Backend::Objects { root, .. } => format!(
                "{root}{}/{}",
                layout::environment(environment).join("/"),
                layout::pending()
            ),
        }
    }
}

fn pending_path(root: &std::path::Path, environment: &str) -> std::path::PathBuf {
    join(root, &layout::environment(environment)).join(layout::pending())
}
