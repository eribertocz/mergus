//! The withdrawn markers `envs/<environment>/withdrawn/<manifest_id>.json` a rollback writes
//! before it moves the pointer back (MG-REQ-0256). Manifests stay immutable: the marker is
//! the signal that one was withdrawn.

use std::path::Path;

use mergus_contracts::canonical_json;
use mergus_ports::{Clock, PortError, Timestamp};
use serde_json::{Value, json};

use crate::error::CatalogError;
use crate::id::ManifestId;
use crate::layout;
use crate::store::{Backend, CatalogStore, join, shown};
use crate::time::rfc3339;

/// The members of a withdrawn marker (MG-REQ-0256).
const MEMBERS: [&str; 4] = ["manifest_id", "reason", "replaced_by", "withdrawn_at"];

/// One rollback of the pointer of an environment: it withdraws manifests and moves the
/// pointer back to an earlier one.
#[derive(Clone, Copy)]
pub struct Rollback<'r> {
    /// The environment.
    pub environment: &'r str,
    /// The manifest the pointer must name when the rollback moves it.
    pub current: &'r ManifestId,
    /// The manifest the pointer moves to, the `replaced_by` of every marker.
    pub target: &'r ManifestId,
    /// The manifests it withdraws.
    pub withdrawn: &'r [ManifestId],
    /// Why they are withdrawn, the `reason` of every marker.
    pub reason: &'r str,
    /// The `withdrawn_at` of every marker and the `moved_at` of the pointer.
    pub at: Timestamp,
    /// The clock that waits between two tries of a pointer lock another writer holds.
    pub clock: &'r dyn Clock,
}

/// A withdrawn marker, as stored (MG-REQ-0256).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    /// The manifest withdrawn.
    pub manifest_id: ManifestId,
    /// When, as `YYYY-MM-DDTHH:MM:SS.mmmZ` (MG-REQ-0253.8).
    pub withdrawn_at: String,
    /// The manifest the pointer moved to.
    pub replaced_by: ManifestId,
    /// Why.
    pub reason: String,
}

impl Withdrawal {
    /// The marker `bytes`, stored at `key`.
    fn parse(bytes: &[u8], key: &str) -> Result<Self, CatalogError> {
        let malformed = || CatalogError::MalformedWithdrawal {
            key: key.to_owned(),
        };
        let value: Value = serde_json::from_slice(bytes).map_err(|_| malformed())?;
        let members = value.as_object().ok_or_else(malformed)?;
        if members.len() != MEMBERS.len() || !MEMBERS.iter().all(|m| members.contains_key(*m)) {
            return Err(malformed());
        }
        let text = |member: &str| members[member].as_str().ok_or_else(malformed);
        let id = |member: &str| ManifestId::parse(text(member)?).ok_or_else(malformed);
        Ok(Self {
            manifest_id: id("manifest_id")?,
            withdrawn_at: text("withdrawn_at")?.to_owned(),
            replaced_by: id("replaced_by")?,
            reason: text("reason")?.to_owned(),
        })
    }
}

impl CatalogStore<'_> {
    /// Rolls the pointer of the environment back: checks that it names `current` and that
    /// the `target` manifest is stored, writes the withdrawn marker of each manifest of
    /// `withdrawn`, and only then moves the pointer to `target` by compare-and-swap against
    /// `current` (MG-REQ-0256, MG-REQ-0248). No manifest is changed.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Conflict`] when the pointer does not name `current`, or
    /// another writer moves it first, with [`CatalogError::NotFound`] when `target` is not
    /// stored, and with [`CatalogError::Port`] when the port fails; the pointer does not move.
    pub fn roll_back(&self, rollback: &Rollback<'_>) -> Result<(), CatalogError> {
        let environment = rollback.environment;
        if self.latest(environment)?.as_ref() != Some(rollback.current) {
            return Err(CatalogError::Conflict {
                environment: environment.to_owned(),
            });
        }
        self.read_manifest(rollback.target)?;
        let at = rfc3339(rollback.at);
        for id in rollback.withdrawn {
            let marker = json!({
                "manifest_id": id.as_str(),
                "withdrawn_at": at,
                "replaced_by": rollback.target.as_str(),
                "reason": rollback.reason,
            });
            self.write_marker(environment, id, canonical_json(&marker).as_bytes())?;
        }
        let pointer = json!({ "manifest_id": rollback.target.as_str(), "moved_at": at });
        self.swap_pointer(
            rollback.clock,
            environment,
            Some(rollback.current),
            canonical_json(&pointer).as_bytes(),
        )
    }

    /// Returns the withdrawn marker of the manifest `id` in `environment`, `None` when it was
    /// never withdrawn.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::MalformedWithdrawal`] when the marker is not a JSON object
    /// with exactly the members of MG-REQ-0256, and with [`CatalogError::Port`] when the port
    /// fails.
    pub fn withdrawal(
        &self,
        environment: &str,
        id: &ManifestId,
    ) -> Result<Option<Withdrawal>, CatalogError> {
        let parts = layout::withdrawn(environment, id);
        let (bytes, key) = match &self.backend {
            Backend::Files { fs, root } => {
                let path = join(root, &parts);
                (fs.read(&path), shown(&path))
            }
            Backend::Objects { store, root } => {
                let key = format!("{root}{}", parts.join("/"));
                (store.get(&key), key)
            }
        };
        match bytes {
            Ok(bytes) => Withdrawal::parse(&bytes, &key).map(Some),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(CatalogError::port(&key, error)),
        }
    }

    /// Writes the marker of `id` atomically (MG-REQ-0246): a temporary file of its own
    /// renamed onto it on a local file system, one object write on an object store. A
    /// manifest withdrawn again gets the marker of its last withdrawal.
    fn write_marker(
        &self,
        environment: &str,
        id: &ManifestId,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        let parts = layout::withdrawn(environment, id);
        match &self.backend {
            Backend::Files { fs, root } => {
                let path = join(root, &parts);
                let failed = |error| CatalogError::port(&shown(&path), error);
                let directory = path.parent().unwrap_or(Path::new(""));
                fs.create_dir_all(directory).map_err(failed)?;
                let temporary = directory.join(format!(".{}.json.tmp", id.as_str()));
                fs.write(&temporary, bytes).map_err(failed)?;
                fs.rename(&temporary, &path).map_err(failed)
            }
            Backend::Objects { store, root } => {
                let key = format!("{root}{}", parts.join("/"));
                store
                    .put(&key, bytes)
                    .map_err(|error| CatalogError::port(&key, error))
            }
        }
    }
}
