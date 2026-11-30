//! A publication writes its documents in order and moves the pointer by compare-and-swap
//! (MG-REQ-0247, MG-REQ-0248).

#[cfg(test)]
mod common;

use std::path::{Path, PathBuf};

use common::{Recording, RecordingObjects, manifest, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, ManifestId, Publication, Sealed, seal};
use mergus_ports::{FileLock, FileSystem, ObjectStore, PortError, Timestamp};
use mergus_sim::SimFileSystem;
use serde_json::Value;

/// The helpers that unwrap.
#[cfg(test)]
mod support {
    use super::*;

    /// The manifest `<digit>` of `prod`, after `previous`, with a state document of its own.
    pub fn sealed(digit: char, previous: Option<&Sealed>) -> Sealed {
        let id = manifest_id(digit);
        let mut body = manifest(&id, previous.map(Sealed::manifest_id));
        body.state_document_id.snapshot = digit.to_string();
        seal(body, previous.map(Sealed::hash)).unwrap()
    }

    pub fn assert_lost(result: Result<(), CatalogError>) {
        let error = result.unwrap_err();
        assert!(matches!(&error, CatalogError::Conflict { environment } if environment == "prod"));
        assert_eq!(error.code(), Some("MG-0201"));
    }
}

use support::{assert_lost, sealed};

/// The publication of `manifest`; only the first manifest of the environment brings a new
/// `catalog_schema`.
fn publication(manifest: &Sealed) -> Publication<'_> {
    let schema: &[u8] = b"schema";
    Publication {
        schema: manifest.previous_manifest_id().is_none().then_some(schema),
        state: b"state",
        manifest,
        moved_at: Timestamp::from_unix_nanos(1_795_000_000_123_456_789),
    }
}

/// The paths a recording file system wrote, created or renamed onto, in order.
fn written(calls: Vec<(String, PathBuf)>) -> Vec<String> {
    calls
        .into_iter()
        .filter(|(name, _)| ["write_new", "rename"].contains(&name.as_str()))
        .map(|(_, path)| path.display().to_string())
        .collect()
}

#[test]
fn mg_req_0247_publication_write_order() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let store = CatalogStore::local(&recording, Path::new("/gold"));
    let first = sealed('1', None);
    store.publish(&publication(&first)).unwrap();
    let manifest = format!("/gold/catalog/manifests/{}.json", first.manifest_id());
    assert_eq!(
        written(recording.calls()),
        [
            "/gold/catalog/ducklake%3Aprod/schema/7.json",
            "/gold/catalog/ducklake%3Aprod/state/1.json",
            manifest.as_str(),
            "/gold/catalog/envs/prod/latest",
        ]
    );
    let pointer: Value = serde_json::from_slice(
        &fs.read(Path::new("/gold/catalog/envs/prod/latest"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        pointer,
        serde_json::json!({
            "manifest_id": first.manifest_id().as_str(),
            "moved_at": "2026-11-18T11:06:40.123Z",
        })
    );

    // Without a structure change, no `catalog_schema` is written.
    let objects = objects();
    let recording = RecordingObjects::new(&objects);
    let store = CatalogStore::object(&recording, "gold");
    let publication = Publication {
        schema: None,
        ..publication(&first)
    };
    store.publish(&publication).unwrap();
    let puts: Vec<String> = recording
        .calls()
        .into_iter()
        .filter(|(name, _)| name.starts_with("put"))
        .map(|(_, key)| key)
        .collect();
    let manifest = format!("gold/catalog/manifests/{}.json", first.manifest_id());
    assert_eq!(
        puts,
        [
            "gold/catalog/ducklake%3Aprod/state/1.json",
            manifest.as_str(),
            "gold/catalog/envs/prod/latest",
        ]
    );
}

/// A file system on which a rival publication moves the pointer just as this one takes its
/// lock.
struct RacingFiles<'a> {
    inner: &'a SimFileSystem,
    rival: Vec<u8>,
}

impl FileSystem for RacingFiles<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write_new(path, contents)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner
            .write(&path.with_file_name("latest"), &self.rival)?;
        self.inner.lock(path)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename(from, to)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

/// An object store on which a rival publication moves the pointer just before this one's
/// conditional put of it.
struct RacingObjects<'a> {
    inner: &'a dyn ObjectStore,
    rival: Vec<u8>,
}

impl ObjectStore for RacingObjects<'_> {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.inner.get(key)
    }
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.inner.put(key, bytes)
    }
    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        if key.ends_with("/latest") {
            self.inner.put(key, &self.rival)?;
        }
        self.inner.put_if(key, bytes, expected)
    }
    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.inner.delete(key)
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        self.inner.list(prefix)
    }
}

fn rival_pointer(id: &ManifestId) -> Vec<u8> {
    format!("{{\"manifest_id\":\"{id}\",\"moved_at\":\"2026-11-17T23:33:20.000Z\"}}").into_bytes()
}

#[test]
fn mg_req_0248_pointer_moves_by_compare_and_swap() {
    let first = sealed('1', None);
    let second = sealed('2', Some(&first));
    let stale = sealed('3', Some(&first));
    let store_objects = objects();
    let fs = SimFileSystem::new();
    for store in [
        CatalogStore::local(&fs, Path::new("/gold")),
        CatalogStore::object(&store_objects, "gold"),
    ] {
        assert_eq!(store.latest("prod").unwrap(), None);
        store.publish(&publication(&first)).unwrap();
        assert_eq!(
            store.latest("prod").unwrap().as_ref(),
            Some(first.manifest_id())
        );
        store.publish(&publication(&second)).unwrap();
        assert_eq!(
            store.latest("prod").unwrap().as_ref(),
            Some(second.manifest_id())
        );

        // A writer whose `previous_manifest_id` is no longer the pointer loses, before it
        // writes anything.
        assert_lost(store.publish(&publication(&stale)));
        assert_eq!(
            store.latest("prod").unwrap().as_ref(),
            Some(second.manifest_id())
        );
        assert!(matches!(
            store.read_manifest(stale.manifest_id()),
            Err(CatalogError::NotFound { .. })
        ));
        // A second first manifest of the environment loses too.
        assert_lost(store.publish(&publication(&sealed('4', None))));
    }

    // A rival moves the pointer between the first check and the swap: this run loses, and
    // the pointer stays where the rival moved it.
    let rival = rival_pointer(&manifest_id('9'));
    let fs = SimFileSystem::new();
    let racing = RacingFiles {
        inner: &fs,
        rival: rival.clone(),
    };
    let store = CatalogStore::local(&racing, Path::new("/gold"));
    assert_lost(store.publish(&publication(&first)));
    assert_eq!(
        fs.read(Path::new("/gold/catalog/envs/prod/latest"))
            .unwrap(),
        rival
    );

    let objects = objects();
    let racing = RacingObjects {
        inner: &objects,
        rival: rival.clone(),
    };
    let store = CatalogStore::object(&racing, "gold");
    assert_lost(store.publish(&publication(&first)));
    assert_eq!(objects.get("gold/catalog/envs/prod/latest").unwrap(), rival);
}
