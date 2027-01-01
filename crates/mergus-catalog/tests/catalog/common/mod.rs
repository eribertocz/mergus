//! Fakes shared by the tests: ports that record every call they receive.

#![allow(dead_code, reason = "each test file uses part of the helpers")]

pub mod race;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mergus_catalog::{CatalogStore, DocumentId, ManifestId, seal};
use mergus_contracts::generated::mergus_manifest_v1::{
    Catalog, Freshness, Health, HealthStatus, MergusManifest, Pin, PinKind, Quality, QualityStatus,
    Table, TableLevel,
};
use mergus_ports::{FileLock, FileSystem, ObjectStore, PortError, Timestamp};
use mergus_sim::{ClockFaults, ObjectStoreFaults, SimClock, SimObjectStore};

/// A file system that records the name and path of every call, then passes it on.
pub struct Recording<'a> {
    pub inner: &'a dyn FileSystem,
    pub calls: Mutex<Vec<(String, PathBuf)>>,
}

impl<'a> Recording<'a> {
    pub fn new(inner: &'a dyn FileSystem) -> Self {
        Self {
            inner,
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> Vec<(String, PathBuf)> {
        self.calls.lock().unwrap().clone()
    }

    fn record(&self, name: &str, path: &Path) {
        self.calls
            .lock()
            .unwrap()
            .push((name.to_owned(), path.to_path_buf()));
    }
}

impl FileSystem for Recording<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.record("read", path);
        self.inner.read(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.record("write", path);
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.record("write_new", path);
        self.inner.write_new(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.record("lock", path);
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.record("remove_file", path);
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.record("remove_dir_all", path);
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.record("rename", to);
        self.inner.rename(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.record("create_dir_all", path);
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.record("list_dir", path);
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.record("exists", path);
        self.inner.exists(path)
    }
}

/// An object store that records the name and key of every call, then passes it on.
pub struct RecordingObjects<'a> {
    pub inner: &'a dyn ObjectStore,
    pub calls: Mutex<Vec<(String, String)>>,
}

impl<'a> RecordingObjects<'a> {
    pub fn new(inner: &'a dyn ObjectStore) -> Self {
        Self {
            inner,
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap().clone()
    }

    fn record(&self, name: &str, key: &str) {
        self.calls
            .lock()
            .unwrap()
            .push((name.to_owned(), key.to_owned()));
    }
}

impl ObjectStore for RecordingObjects<'_> {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.record("get", key);
        self.inner.get(key)
    }

    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.record("put", key);
        self.inner.put(key, bytes)
    }

    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        self.record("put_if", key);
        self.inner.put_if(key, bytes, expected)
    }

    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.record("delete", key);
        self.inner.delete(key)
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        self.record("list", prefix);
        self.inner.list(prefix)
    }
}

/// The identifier of a catalog document.
pub fn document_id(origin: &str, snapshot: &str) -> DocumentId {
    DocumentId {
        origin: origin.to_owned(),
        snapshot: snapshot.to_owned(),
    }
}

/// The manifest identifier `<digit>` repeated 32 times.
pub fn manifest_id(digit: char) -> ManifestId {
    ManifestId::parse(&digit.to_string().repeat(32)).unwrap()
}

/// A manifest without `previous_hash` and `hash`, that names its predecessor: one DuckLake
/// table at level A.
pub fn manifest(id: &ManifestId, previous: Option<&ManifestId>) -> MergusManifest {
    let document = DocumentId {
        origin: "ducklake:prod".to_owned(),
        snapshot: "7".to_owned(),
    };
    MergusManifest {
        contract: "mergus_manifest".to_owned(),
        contract_version: 1,
        manifest_id: id.as_str().to_owned(),
        environment: "prod".to_owned(),
        previous_manifest_id: previous.map(|id| id.as_str().to_owned()),
        base_manifest_id: None,
        schema_document_id: document.clone(),
        state_document_id: document,
        published_at: "2026-11-29T12:00:00.000Z".to_owned(),
        readable_until: "2026-12-06T12:00:00.000Z".to_owned(),
        catalogs: vec![Catalog {
            engine: "ducklake".to_owned(),
            location: "s3://lake/gold/".to_owned(),
            data_path: None,
            snapshot_id: "7".to_owned(),
        }],
        tables: vec![table()],
        model_hash: Some("sha256:00".to_owned()),
        run_id: "0af7651916cd43dd8448eb211c80319c".to_owned(),
        mergus_version: "0.5.0".to_owned(),
        source_commit: None,
        previous_hash: None,
        hash: String::new(),
    }
}

/// A DuckLake table at level A, pinned to snapshot 7.
pub fn table() -> Table {
    Table {
        name: "orders".to_owned(),
        physical: "gold.orders".to_owned(),
        definition: None,
        fingerprint: None,
        level: TableLevel::A,
        engine: "ducklake".to_owned(),
        location: "s3://lake/gold/".to_owned(),
        encrypted: false,
        data_version: Some("7".to_owned()),
        data_token: Some("7".to_owned()),
        row_count: Some(10),
        live: false,
        older_inputs: None,
        lineage: None,
        lineage_cause: None,
        freshness: Freshness {
            data_as_of: Some("2026-11-29T11:00:00.000Z".to_owned()),
            fresh: Some("1h".to_owned()),
        },
        pin: Pin {
            kind: PinKind::DucklakeSnapshot,
            snapshot_id: Some("7".to_owned()),
            version: None,
            files: None,
            table: None,
        },
        quality: Quality {
            status: QualityStatus::Passed,
            passed: 2,
            warned: 0,
            failed: 0,
        },
        health: Health {
            status: HealthStatus::Healthy,
            reason: None,
        },
        pii: None,
    }
}

/// An object store without faults.
pub fn objects() -> SimObjectStore {
    SimObjectStore::new(
        1,
        ObjectStoreFaults::default(),
        Arc::new(SimClock::new(
            1,
            Timestamp::from_unix_nanos(0),
            ClockFaults::default(),
        )),
    )
}

/// Writes the chain `1 <- 2 <- 3` and returns the path of each manifest file.
pub fn chain(store: &CatalogStore<'_>) -> Vec<String> {
    let mut previous: Option<(mergus_catalog::ManifestId, String)> = None;
    let mut paths = Vec::new();
    for digit in ['1', '2', '3'] {
        let id = manifest_id(digit);
        let body = manifest(&id, previous.as_ref().map(|(id, _)| id));
        let sealed = seal(body, previous.as_ref().map(|(_, hash)| hash.as_str())).unwrap();
        store.write_manifest(&id, sealed.bytes()).unwrap();
        paths.push(format!("/gold/catalog/manifests/{}.json", id.as_str()));
        previous = Some((id, sealed.hash().to_owned()));
    }
    paths
}
