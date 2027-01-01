//! The publisher lease `envs/<environment>/.lease`, beside the pointer (MG-REQ-0734.1,
//! MG-REQ-0246.1): who may move the pointer of an environment. On a local disk every read and
//! write holds the lock of the pointer and the version of a lease is its bytes; on an object
//! store the version is the bytes the conditional writes compare (MG-REQ-0734.2).

use std::path::PathBuf;

use mergus_contracts::canonical_json;
use mergus_ports::{Clock, FileSystem, ObjectStore, PortError, Timestamp};
use serde_json::{Value, json};

use crate::error::CatalogError;
use crate::layout;
use crate::store::{Backend, CatalogStore, join, shown};
use crate::time::{parse_rfc3339, rfc3339};

/// The file name of the lease in the directory of its environment.
const LEASE: &str = ".lease";

/// The temporary file a local file system writes a new lease into.
const TEMPORARY: &str = ".lease.tmp";

/// The lock of the pointer, which every read and write of the lease holds on a local disk.
const LOCK: &str = ".latest.lock";

/// A publisher lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    /// The run that holds it.
    pub run_id: String,
    /// The command of that run: `run`, `backfill`, `promote` or `rollback`.
    pub command: String,
    /// The host the run runs on.
    pub host: String,
    /// The absolute root of the project of the run.
    pub project: String,
    /// The process id of the run.
    pub pid: u32,
    /// When the run took it.
    pub acquired_at: Timestamp,
    /// Two minutes after its last write.
    pub expires_at: Timestamp,
}

/// The version of a lease: the bytes last read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseVersion(Vec<u8>);

impl Lease {
    /// The canonical JSON of the lease.
    fn bytes(&self) -> Vec<u8> {
        canonical_json(&json!({
            "run_id": self.run_id,
            "command": self.command,
            "host": self.host,
            "project": self.project,
            "pid": self.pid,
            "acquired_at": rfc3339(self.acquired_at),
            "expires_at": rfc3339(self.expires_at),
        }))
        .into_bytes()
    }

    /// The lease of `bytes`, `None` when they are not one.
    fn parse(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            run_id: text("run_id")?,
            command: text("command")?,
            host: text("host")?,
            project: text("project")?,
            pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
            acquired_at: parse_rfc3339(&text("acquired_at")?)?,
            expires_at: parse_rfc3339(&text("expires_at")?)?,
        })
    }
}

/// What a lease read finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeaseFound {
    /// No lease.
    Absent,
    /// A lease and its version.
    Held(Lease, LeaseVersion),
    /// A file that is not a lease, with its version: a writer that died mid-write left it,
    /// and it is replaced as a dead lease is.
    Unreadable(LeaseVersion),
}

/// Whether `bytes`, those of the file of a lease, are a lease that names the run `run_id`.
#[must_use]
pub fn names_run(bytes: &[u8], run_id: &str) -> bool {
    Lease::parse(bytes).is_some_and(|lease| lease.run_id == run_id)
}

impl CatalogStore<'_> {
    /// The file of the lease of `environment`; `None` on an object store.
    #[must_use]
    pub fn lease_file(&self, environment: &str) -> Option<PathBuf> {
        match &self.backend {
            Backend::Files { root, .. } => {
                Some(join(root, &layout::environment(environment)).join(LEASE))
            }
            Backend::Objects { .. } => None,
        }
    }

    /// Reads the lease of `environment`.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Conflict`] when the lock of the pointer stays held, and
    /// with [`CatalogError::Port`] when the port fails.
    pub fn read_lease(
        &self,
        clock: &dyn Clock,
        environment: &str,
    ) -> Result<LeaseFound, CatalogError> {
        self.with_lease(clock, environment, |slot| slot.read().map(found))
    }

    /// Writes `lease` when the lease of `environment` is still at `expected`, `None` for
    /// absent; returns its new version, or `None` when another writer changed it first.
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Conflict`] when the lock of the pointer stays held, and
    /// with [`CatalogError::Port`] when the port fails.
    pub fn write_lease(
        &self,
        clock: &dyn Clock,
        environment: &str,
        expected: Option<&LeaseVersion>,
        lease: &Lease,
    ) -> Result<Option<LeaseVersion>, CatalogError> {
        let bytes = lease.bytes();
        self.with_lease(clock, environment, |slot| {
            slot.write_if(expected.map(|version| version.0.as_slice()), &bytes)
                .map(|written| written.then(|| LeaseVersion(bytes.clone())))
        })
    }

    /// Removes the lease of `environment` when it is still at `expected`; returns whether it
    /// did (MG-REQ-0734.7).
    ///
    /// # Errors
    ///
    /// Fails with [`CatalogError::Conflict`] when the lock of the pointer stays held, and
    /// with [`CatalogError::Port`] when the port fails.
    pub fn remove_lease(
        &self,
        clock: &dyn Clock,
        environment: &str,
        expected: &LeaseVersion,
    ) -> Result<bool, CatalogError> {
        self.with_lease(clock, environment, |slot| slot.remove_if(&expected.0))
    }

    /// Runs `body` on the lease slot of `environment`, under the lock of the pointer on a
    /// local disk.
    fn with_lease<T>(
        &self,
        clock: &dyn Clock,
        environment: &str,
        body: impl FnOnce(&Slot<'_>) -> Result<T, CatalogError>,
    ) -> Result<T, CatalogError> {
        match &self.backend {
            Backend::Files { fs, root } => {
                let directory = join(root, &layout::environment(environment));
                let path = directory.join(LEASE);
                let key = shown(&path);
                let failed = |error: PortError| CatalogError::port(&key, error);
                fs.create_dir_all(&directory).map_err(failed)?;
                let Some(_held) =
                    crate::pointer::lock(*fs, clock, &directory.join(LOCK)).map_err(failed)?
                else {
                    return Err(CatalogError::Conflict {
                        environment: environment.to_owned(),
                    });
                };
                body(&Slot::File {
                    fs: *fs,
                    path,
                    temporary: directory.join(TEMPORARY),
                })
            }
            Backend::Objects { store, root } => body(&Slot::Object {
                store: *store,
                key: format!(
                    "{root}{}/{LEASE}",
                    layout::environment(environment).join("/")
                ),
            }),
        }
    }
}

/// Where a lease is kept.
enum Slot<'a> {
    File {
        fs: &'a dyn FileSystem,
        path: PathBuf,
        temporary: PathBuf,
    },
    Object {
        store: &'a dyn ObjectStore,
        key: String,
    },
}

impl Slot<'_> {
    fn key(&self) -> String {
        match self {
            Self::File { path, .. } => shown(path),
            Self::Object { key, .. } => key.clone(),
        }
    }

    fn read(&self) -> Result<Option<Vec<u8>>, CatalogError> {
        let read = match self {
            Self::File { fs, path, .. } => fs.read(path),
            Self::Object { store, key } => store.get(key),
        };
        match read {
            Ok(bytes) => Ok(Some(bytes)),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(CatalogError::port(&self.key(), error)),
        }
    }

    fn write_if(&self, expected: Option<&[u8]>, bytes: &[u8]) -> Result<bool, CatalogError> {
        let failed = |error: PortError| CatalogError::port(&self.key(), error);
        match self {
            Self::File {
                fs,
                path,
                temporary,
            } => {
                if self.read()?.as_deref() != expected {
                    return Ok(false);
                }
                fs.write(temporary, bytes).map_err(failed)?;
                fs.rename(temporary, path).map_err(failed)?;
                Ok(true)
            }
            Self::Object { store, key } => match store.put_if(key, bytes, expected) {
                Ok(()) => Ok(true),
                Err(PortError::Conflict(_)) => Ok(false),
                Err(error) => Err(failed(error)),
            },
        }
    }

    fn remove_if(&self, expected: &[u8]) -> Result<bool, CatalogError> {
        if self.read()?.as_deref() != Some(expected) {
            return Ok(false);
        }
        let removed = match self {
            Self::File { fs, path, .. } => fs.remove_file(path),
            Self::Object { store, key } => store.delete(key),
        };
        match removed {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(true),
            Err(error) => Err(CatalogError::port(&self.key(), error)),
        }
    }
}

/// What the bytes of a lease slot hold.
fn found(bytes: Option<Vec<u8>>) -> LeaseFound {
    match bytes {
        None => LeaseFound::Absent,
        Some(bytes) => match Lease::parse(&bytes) {
            Some(lease) => LeaseFound::Held(lease, LeaseVersion(bytes)),
            None => LeaseFound::Unreadable(LeaseVersion(bytes)),
        },
    }
}
