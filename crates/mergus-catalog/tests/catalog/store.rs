//! The catalog store: where documents go, and how they are written (MG-REQ-0245,
//! MG-REQ-0246, MG-REQ-0257).

#[cfg(test)]
use crate::common;

use std::path::Path;
use std::sync::Arc;

use common::{Recording, RecordingObjects, document_id, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, DocumentKind, Lease, encode, names_run};
use mergus_ports::{FileSystem, ObjectStore, Timestamp};
use mergus_sim::{ClockFaults, CrashingFileSystem, SimClock, SimCrash, SimFileSystem};

#[test]
fn mg_req_0245_documents_never_overwritten() {
    assert_eq!(encode("ducklake:prod"), "ducklake%3Aprod");
    assert_eq!(encode("a-b_C9"), "a-b_C9");
    assert_eq!(encode("é/ ."), "%C3%A9%2F%20%2E");

    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/lake/gold"));
    let id = document_id("ducklake:prod", "v/7");
    store
        .write_document(DocumentKind::Schema, &id, b"first")
        .unwrap();
    store
        .write_document(DocumentKind::State, &id, b"state")
        .unwrap();
    let schema = Path::new("/lake/gold/catalog/ducklake%3Aprod/schema/v%2F7.json");
    let state = Path::new("/lake/gold/catalog/ducklake%3Aprod/state/v%2F7.json");
    assert_eq!(fs.read(schema).unwrap(), b"first");
    assert_eq!(fs.read(state).unwrap(), b"state");

    let again = store.write_document(DocumentKind::Schema, &id, b"second");
    assert!(
        matches!(again, Err(CatalogError::AlreadyExists { .. })),
        "{again:?}"
    );
    assert_eq!(fs.read(schema).unwrap(), b"first");
    assert_eq!(
        store.read_document(DocumentKind::Schema, &id).unwrap(),
        b"first"
    );

    let manifest = manifest_id('a');
    store.write_manifest(&manifest, b"{}").unwrap();
    let path = format!("/lake/gold/catalog/manifests/{}.json", manifest.as_str());
    assert_eq!(fs.read(Path::new(&path)).unwrap(), b"{}");
    let again = store.write_manifest(&manifest, b"{\"changed\":true}");
    assert!(
        matches!(again, Err(CatalogError::AlreadyExists { .. })),
        "{again:?}"
    );
    assert_eq!(store.read_manifest(&manifest).unwrap(), b"{}");
}

#[test]
fn mg_req_0245_objects_never_overwritten() {
    let id = document_id("ducklake:prod", "v/7");
    let objects = objects();
    let store = CatalogStore::object(&objects, "s3://bucket/gold/");
    store
        .write_document(DocumentKind::State, &id, b"first")
        .unwrap();
    let key = "s3://bucket/gold/catalog/ducklake%3Aprod/state/v%2F7.json";
    assert_eq!(objects.get(key).unwrap(), b"first");
    let again = store.write_document(DocumentKind::State, &id, b"second");
    assert!(
        matches!(again, Err(CatalogError::AlreadyExists { .. })),
        "{again:?}"
    );
    assert_eq!(objects.get(key).unwrap(), b"first");
}

#[test]
fn mg_req_0246_document_writes_are_atomic() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let store = CatalogStore::local(&recording, Path::new("/gold"));
    let id = document_id("ducklake:prod", "3");
    store
        .write_document(DocumentKind::Schema, &id, b"doc")
        .unwrap();
    let target = Path::new("/gold/catalog/ducklake%3Aprod/schema/3.json");
    let calls = recording.calls();
    assert!(
        !calls
            .iter()
            .any(|(name, path)| name == "write" && path == target),
        "the document is never written in place: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(name, path)| name == "write_new" && path == target),
        "the document appears by one create-new write: {calls:?}"
    );

    // The process dies at the create-new write, step 1.
    let shared: Arc<dyn FileSystem> = Arc::new(SimFileSystem::new());
    let crashing = CrashingFileSystem::new(Arc::clone(&shared), Arc::new(SimCrash::at(1)));
    let store = CatalogStore::local(&crashing, Path::new("/gold"));
    let crashed = store.write_document(DocumentKind::State, &id, b"doc");
    assert!(crashed.is_err());
    let state = Path::new("/gold/catalog/ducklake%3Aprod/state/3.json");
    assert!(!shared.exists(state).unwrap(), "no partial document");
    let store = CatalogStore::local(&*shared, Path::new("/gold"));
    store
        .write_document(DocumentKind::State, &id, b"doc")
        .unwrap();
    assert_eq!(shared.read(state).unwrap(), b"doc");
}

#[test]
fn mg_req_0246_object_writes_are_one_put() {
    let objects = objects();
    let recording = RecordingObjects::new(&objects);
    let store = CatalogStore::object(&recording, "gold");
    store.write_manifest(&manifest_id('b'), b"{}").unwrap();
    let puts: Vec<String> = recording
        .calls()
        .into_iter()
        .filter(|(name, _)| name.starts_with("put"))
        .map(|(_, key)| key)
        .collect();
    let key = format!("gold/catalog/manifests/{}.json", manifest_id('b').as_str());
    assert_eq!(puts, vec![key], "one object write per document");
}

#[test]
fn mg_req_0257_documents_never_deleted() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let objects = objects();
    let recording_objects = RecordingObjects::new(&objects);
    let id = document_id("ducklake:prod", "1");
    for store in [
        CatalogStore::local(&recording, Path::new("/gold")),
        CatalogStore::object(&recording_objects, "gold"),
    ] {
        for kind in [DocumentKind::Schema, DocumentKind::State] {
            store.write_document(kind, &id, b"one").unwrap();
            assert!(store.write_document(kind, &id, b"two").is_err());
            assert_eq!(store.read_document(kind, &id).unwrap(), b"one");
        }
        store.write_manifest(&manifest_id('c'), b"{}").unwrap();
        assert!(store.write_manifest(&manifest_id('c'), b"[]").is_err());
        assert_eq!(store.read_manifest(&manifest_id('c')).unwrap(), b"{}");
    }
    let removed: Vec<_> = recording
        .calls()
        .into_iter()
        .filter(|(name, _)| name.starts_with("remove"))
        .collect();
    assert!(removed.is_empty(), "no file is removed: {removed:?}");
    let deleted: Vec<_> = recording_objects
        .calls()
        .into_iter()
        .filter(|(name, _)| name == "delete")
        .collect();
    assert!(deleted.is_empty(), "no object is deleted: {deleted:?}");
}

/// The file of a lease, in a catalog of files, and the run that it names.
#[test]
fn mg_req_0734_4_the_file_of_a_lease_names_its_run() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/lake/gold"));
    let now = Timestamp::from_unix_nanos(0);
    let lease = Lease {
        run_id: "a1".to_owned(),
        command: "run".to_owned(),
        host: "alpha".to_owned(),
        project: "/project".to_owned(),
        pid: 7,
        acquired_at: now,
        expires_at: now,
    };
    let clock = SimClock::new(1, now, ClockFaults::default());
    store.write_lease(&clock, "prod", None, &lease).unwrap();
    let file = store.lease_file("prod").unwrap();
    assert_eq!(file, Path::new("/lake/gold/catalog/envs/prod/.lease"));
    let bytes = fs.read(&file).unwrap();
    assert!(names_run(&bytes, "a1"));
    assert!(!names_run(&bytes, "a"));
    assert!(!names_run(b"no lease", "a1"));

    let objects = objects();
    let remote = CatalogStore::object(&objects, "lake/gold");
    assert_eq!(remote.lease_file("prod"), None);
}
