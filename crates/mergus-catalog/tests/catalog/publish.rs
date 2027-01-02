//! A publication writes its documents in order and moves the pointer by compare-and-swap
//! (MG-REQ-0247, MG-REQ-0248).

#[cfg(test)]
use crate::common;

use std::path::{Path, PathBuf};
use std::sync::Barrier;

use common::race::{RacingFiles, RacingObjects};
use common::{Recording, RecordingObjects, manifest, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, DocumentKind, Publication, Sealed, seal};
use mergus_contracts::{MANIFEST_POINTER_SCHEMA, Schema};
use mergus_ports::real::{RealClock, RealFileSystem};
use mergus_ports::{FileSystem, ObjectStore, Timestamp};
use mergus_sim::SimFileSystem;
use serde_json::Value;

/// The pointer of `prod` under the gold `/gold` of a local disk.
const POINTER: &str = "/gold/catalog/envs/prod/latest";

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

    /// Publishes 1, then 2 after it, then checks that a stale 3 and a second first
    /// manifest lose before they write anything.
    pub fn swaps(store: &CatalogStore<'_>) {
        let first = sealed('1', None);
        let second = sealed('2', Some(&first));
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

        let stale = sealed('3', Some(&first));
        assert_lost(store.publish(&publication(&stale)));
        assert_eq!(
            store.latest("prod").unwrap().as_ref(),
            Some(second.manifest_id())
        );
        assert!(matches!(
            store.read_manifest(stale.manifest_id()),
            Err(CatalogError::NotFound { .. })
        ));
        assert_lost(store.publish(&publication(&sealed('4', None))));
    }

    /// Two threads publish a first manifest of `prod` on the real disk at once; returns
    /// their results.
    pub fn race_on_disk(gold: &Path) -> Vec<Result<(), CatalogError>> {
        let fs = RealFileSystem;
        let store = CatalogStore::local(&fs, gold);
        let one = sealed('1', None);
        let two = sealed('2', None);
        let barrier = Barrier::new(2);
        std::thread::scope(|scope| {
            let handles: Vec<_> = [&one, &two]
                .into_iter()
                .map(|manifest| {
                    let (store, barrier) = (&store, &barrier);
                    scope.spawn(move || {
                        barrier.wait();
                        store.publish(&publication(manifest))
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        })
    }
}

use support::{assert_lost, race_on_disk, sealed, swaps};

/// The clock that paces the tries of a busy pointer lock.
static CLOCK: std::sync::LazyLock<RealClock> = std::sync::LazyLock::new(RealClock::new);

/// The publication of `manifest`; only the first manifest of the environment brings a new
/// `catalog_schema`.
fn publication(manifest: &Sealed) -> Publication<'_> {
    let schema: &[u8] = b"schema";
    Publication {
        schema: manifest.previous_manifest_id().is_none().then_some(schema),
        state: b"state",
        manifest,
        moved_at: Timestamp::from_unix_nanos(1_795_000_000_123_456_789),
        clock: &*CLOCK,
    }
}

/// The paths a recording file system wrote, created or renamed onto, in order.
fn written(calls: Vec<(String, PathBuf)>) -> Vec<PathBuf> {
    calls
        .into_iter()
        .filter(|(name, _)| ["write_new", "rename"].contains(&name.as_str()))
        .map(|(_, path)| path)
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
    let expected = [
        "/gold/catalog/ducklake%3Aprod/schema/7.json",
        "/gold/catalog/ducklake%3Aprod/state/1.json",
        manifest.as_str(),
        POINTER,
    ];
    // Paths compare by component, so `/` and `\` are the same separator on Windows.
    assert_eq!(written(recording.calls()), expected.map(PathBuf::from));
    let pointer: Value = serde_json::from_slice(&fs.read(Path::new(POINTER)).unwrap()).unwrap();
    let moved = serde_json::json!({
        "manifest_id": first.manifest_id().as_str(),
        "moved_at": "2026-11-18T11:06:40.123Z",
    });
    assert_eq!(pointer, moved);
}

#[test]
fn mg_req_0247_publication_without_structure_change() {
    let objects = objects();
    let recording = RecordingObjects::new(&objects);
    let store = CatalogStore::object(&recording, "gold");
    let first = sealed('1', None);
    let publication = Publication {
        schema: None,
        ..publication(&first)
    };
    // The manifest names a `catalog_schema` that must already be stored.
    let missing = store.publish(&publication);
    assert!(
        matches!(missing, Err(CatalogError::NotFound { .. })),
        "{missing:?}"
    );
    assert_eq!(store.latest("prod").unwrap(), None);
    let schema = first.schema_document_id();
    store
        .write_document(DocumentKind::Schema, schema, b"schema")
        .unwrap();
    store.publish(&publication).unwrap();
    let manifest = format!("gold/catalog/manifests/{}.json", first.manifest_id());
    let puts: Vec<String> = recording
        .calls()
        .into_iter()
        .filter(|(name, _)| name.starts_with("put"))
        .map(|(_, key)| key)
        .collect();
    let expected = [
        "gold/catalog/ducklake%3Aprod/schema/7.json",
        "gold/catalog/ducklake%3Aprod/state/1.json",
        manifest.as_str(),
        "gold/catalog/envs/prod/latest",
    ];
    assert_eq!(puts, expected);
}

/// MG-REQ-0906.4: a command that ends what another left may find it ended, or ended in part.
#[test]
fn mg_req_0906_4_a_publication_is_ended_once() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let store = CatalogStore::local(&recording, Path::new("/gold"));
    let first = sealed('1', None);
    // The other command stopped before the pointer moved: what it wrote is kept.
    let schema = first.schema_document_id();
    store
        .write_document(DocumentKind::Schema, schema, b"schema")
        .unwrap();
    let id = first.manifest_id();
    store.write_manifest(id, first.bytes()).unwrap();
    recording.calls();
    store.publish(&publication(&first)).unwrap();
    assert_eq!(
        store.latest("prod").unwrap().as_ref(),
        Some(first.manifest_id())
    );
    // Its pointer moved: nothing is written again.
    let before = fs.read(Path::new(POINTER)).unwrap();
    let wrote = written(recording.calls()).len();
    let later = Publication {
        moved_at: Timestamp::from_unix_nanos(1_795_000_001_000_000_000),
        ..publication(&first)
    };
    store.publish(&later).unwrap();
    assert_eq!(fs.read(Path::new(POINTER)).unwrap(), before);
    assert_eq!(written(recording.calls()).len(), wrote);
    // What another wrote under the same name is not of this publication.
    let second = sealed('2', Some(&first));
    let id = second.manifest_id();
    store.write_manifest(id, b"of another").unwrap();
    let refused = store.publish(&publication(&second));
    assert!(matches!(refused, Err(CatalogError::AlreadyExists { .. })));
    assert_eq!(fs.read(Path::new(POINTER)).unwrap(), before);
}

#[test]
fn mg_req_0247_unchanged_state_publishes_again() {
    // A publication that wrote no gold table keeps the previous snapshot, so its
    // `catalog_state` is already stored with the same bytes.
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let first = sealed('1', None);
    store.publish(&publication(&first)).unwrap();
    let mut body = manifest(&manifest_id('2'), Some(first.manifest_id()));
    body.state_document_id = first.state_document_id().clone();
    let second = seal(body, Some(first.hash())).unwrap();
    store.publish(&publication(&second)).unwrap();
    assert_eq!(
        store.latest("prod").unwrap().as_ref(),
        Some(second.manifest_id())
    );

    // Different bytes under a stored identifier are still refused.
    let mut body = manifest(&manifest_id('3'), Some(second.manifest_id()));
    body.state_document_id = first.state_document_id().clone();
    let third = seal(body, Some(second.hash())).unwrap();
    let changed = Publication {
        state: b"other state",
        ..publication(&third)
    };
    let refused = store.publish(&changed);
    assert!(
        matches!(refused, Err(CatalogError::AlreadyExists { .. })),
        "{refused:?}"
    );
    assert_eq!(
        store.latest("prod").unwrap().as_ref(),
        Some(second.manifest_id())
    );
}

#[test]
fn mg_req_0248_pointer_moves_by_compare_and_swap() {
    let fs = SimFileSystem::new();
    swaps(&CatalogStore::local(&fs, Path::new("/gold")));
    let objects = objects();
    swaps(&CatalogStore::object(&objects, "gold"));
}

#[test]
fn mg_req_0248_lost_race_moves_nothing() {
    // A rival moves the pointer between the first check and the swap: this run loses, and
    // the pointer stays where the rival moved it.
    let first = sealed('1', None);
    let rival = format!(
        "{{\"manifest_id\":\"{}\",\"moved_at\":\"2026-11-17T23:33:20.000Z\"}}",
        manifest_id('9')
    )
    .into_bytes();
    let fs = SimFileSystem::new();
    let racing = RacingFiles {
        inner: &fs,
        rival: rival.clone(),
    };
    assert_lost(CatalogStore::local(&racing, Path::new("/gold")).publish(&publication(&first)));
    assert_eq!(fs.read(Path::new(POINTER)).unwrap(), rival);

    let objects = objects();
    let racing = RacingObjects {
        inner: &objects,
        rival: rival.clone(),
    };
    assert_lost(CatalogStore::object(&racing, "gold").publish(&publication(&first)));
    assert_eq!(objects.get("gold/catalog/envs/prod/latest").unwrap(), rival);
}

#[test]
fn mg_req_0248_one_concurrent_writer_publishes_on_a_real_disk() {
    for _ in 0..20 {
        let gold = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-catalog-race");
        let results = race_on_disk(&gold);
        let won = results.iter().filter(|result| result.is_ok()).count();
        assert_eq!(won, 1, "{results:?}");
        let lost = results.into_iter().find(Result::is_err).unwrap();
        assert_lost(lost);
    }
}

#[test]
fn mg_req_0248_malformed_pointer_is_refused() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    fs.create_dir_all(Path::new("/gold/catalog/envs/prod"))
        .unwrap();
    let id = manifest_id('1');
    for pointer in [
        "not json".to_owned(),
        format!("{{\"manifest_id\":\"{id}\"}}"),
        format!("{{\"manifest_id\":\"{id}\",\"moved_at\":\"yesterday\"}}"),
        format!("{{\"manifest_id\":\"{id}\",\"moved_at\":\"2026-11-17T23:33:20.000Z\",\"x\":1}}"),
        "{\"manifest_id\":\"0\",\"moved_at\":\"2026-11-17T23:33:20.000Z\"}".to_owned(),
    ] {
        fs.write(Path::new(POINTER), pointer.as_bytes()).unwrap();
        let error = store.latest("prod").unwrap_err();
        assert!(
            matches!(error, CatalogError::MalformedPointer { .. }),
            "{pointer}"
        );
        assert_eq!(error.code(), Some("MG-0203"));
    }
}

#[test]
fn mg_req_0253_4_pointer_validates_against_its_schema() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/mergus_manifest/v1/latest.schema.json");
    let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
    assert_eq!(
        text, MANIFEST_POINTER_SCHEMA,
        "the schema the crate validates with"
    );
    let schema = Schema::parse(&text).unwrap();

    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    store.publish(&publication(&sealed('1', None))).unwrap();
    let written: Value = serde_json::from_slice(&fs.read(Path::new(POINTER)).unwrap()).unwrap();
    assert_eq!(
        schema.validate(&written),
        Vec::new(),
        "a written pointer is valid"
    );

    let id = manifest_id('1');
    for pointer in [
        serde_json::json!({"manifest_id": id.as_str()}),
        serde_json::json!({"moved_at": "2026-11-17T23:33:20.000Z"}),
        serde_json::json!({"manifest_id": 1, "moved_at": "2026-11-17T23:33:20.000Z"}),
        serde_json::json!({"manifest_id": id.as_str(), "moved_at": null}),
        serde_json::json!({"manifest_id": id.as_str(), "moved_at": "2026-11-17T23:33:20.000Z", "x": 1}),
        serde_json::json!([id.as_str()]),
    ] {
        assert!(
            !schema.validate(&pointer).is_empty(),
            "{pointer} is refused"
        );
        fs.write(Path::new(POINTER), pointer.to_string().as_bytes())
            .unwrap();
        assert!(
            matches!(
                store.latest("prod"),
                Err(CatalogError::MalformedPointer { .. })
            ),
            "{pointer}"
        );
    }
}
