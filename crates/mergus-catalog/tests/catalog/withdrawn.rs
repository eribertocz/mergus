//! A rollback writes the withdrawn marker of each manifest it withdraws before it moves the
//! pointer, and changes no manifest (MG-REQ-0256).

#[cfg(test)]
use crate::common;

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use common::{Recording, RecordingObjects, manifest, manifest_id, objects};
use mergus_catalog::{
    CatalogError, CatalogStore, ManifestId, Publication, Rollback, Sealed, Withdrawal, seal,
};
use mergus_ports::real::RealClock;
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::SimFileSystem;
use serde_json::Value;

/// The clock that paces the tries of a busy pointer lock.
static CLOCK: LazyLock<RealClock> = LazyLock::new(RealClock::new);

/// The time of the rollback, `2026-11-18T11:06:40.123Z`.
const AT: i128 = 1_795_000_000_123_456_789;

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

    /// Publishes the chain `1 <- 2 <- 3` of `prod` and returns it.
    pub fn publish_chain(store: &CatalogStore<'_>) -> Vec<Sealed> {
        let mut chain: Vec<Sealed> = Vec::new();
        for digit in ['1', '2', '3'] {
            let manifest = sealed(digit, chain.last());
            let schema: &[u8] = b"schema";
            store
                .publish(&Publication {
                    schema: chain.is_empty().then_some(schema),
                    state: b"state",
                    manifest: &manifest,
                    moved_at: Timestamp::from_unix_nanos(0),
                    clock: &*CLOCK,
                })
                .unwrap();
            chain.push(manifest);
        }
        chain
    }
}

use support::publish_chain;

/// The rollback of `prod` from 3 to 1, withdrawing 3 and 2.
fn rollback<'r>(
    withdrawn: &'r [ManifestId],
    current: &'r ManifestId,
    target: &'r ManifestId,
) -> Rollback<'r> {
    Rollback {
        environment: "prod",
        current,
        target,
        withdrawn,
        reason: "bad data in orders",
        at: Timestamp::from_unix_nanos(AT),
        clock: &*CLOCK,
    }
}

fn marker(withdrawn: &ManifestId, target: &ManifestId) -> Withdrawal {
    Withdrawal {
        manifest_id: withdrawn.clone(),
        withdrawn_at: "2026-11-18T11:06:40.123Z".to_owned(),
        replaced_by: target.clone(),
        reason: "bad data in orders".to_owned(),
    }
}

/// The paths a recording file system created or renamed onto, in order.
fn written(calls: &[(String, PathBuf)]) -> Vec<PathBuf> {
    calls
        .iter()
        .filter(|(name, _)| ["write_new", "rename"].contains(&name.as_str()))
        .map(|(_, path)| path.clone())
        .collect()
}

#[test]
fn mg_req_0256_rollback_marks_withdrawn() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let store = CatalogStore::local(&recording, Path::new("/gold"));
    let chain = publish_chain(&store);
    let ids: Vec<ManifestId> = chain.iter().map(|m| m.manifest_id().clone()).collect();
    let before = recording.calls().len();
    let withdrawn = [ids[2].clone(), ids[1].clone()];
    store
        .roll_back(&rollback(&withdrawn, &ids[2], &ids[0]))
        .unwrap();

    // Each marker is in place before the pointer moves, and no manifest is written.
    let renamed = written(&recording.calls()[before..]);
    let expected = [
        format!("/gold/catalog/envs/prod/withdrawn/{}.json", ids[2]),
        format!("/gold/catalog/envs/prod/withdrawn/{}.json", ids[1]),
        "/gold/catalog/envs/prod/latest".to_owned(),
    ];
    assert_eq!(renamed, expected.map(PathBuf::from));

    let path = format!("/gold/catalog/envs/prod/withdrawn/{}.json", ids[2]);
    let stored: Value = serde_json::from_slice(&fs.read(Path::new(&path)).unwrap()).unwrap();
    let members = serde_json::json!({
        "manifest_id": ids[2].as_str(),
        "withdrawn_at": "2026-11-18T11:06:40.123Z",
        "replaced_by": ids[0].as_str(),
        "reason": "bad data in orders",
    });
    assert_eq!(stored, members);
    for id in &withdrawn {
        assert_eq!(
            store.withdrawal("prod", id).unwrap(),
            Some(marker(id, &ids[0]))
        );
    }
    assert_eq!(store.withdrawal("prod", &ids[0]).unwrap(), None);
    assert_eq!(store.latest("prod").unwrap().as_ref(), Some(&ids[0]));

    // Manifests stay immutable.
    for manifest in &chain {
        assert_eq!(
            store.read_manifest(manifest.manifest_id()).unwrap(),
            manifest.bytes()
        );
    }
}

#[test]
fn mg_req_0256_rollback_marks_withdrawn_on_object_store() {
    let objects = objects();
    let recording = RecordingObjects::new(&objects);
    let store = CatalogStore::object(&recording, "gold");
    let chain = publish_chain(&store);
    let ids: Vec<ManifestId> = chain.iter().map(|m| m.manifest_id().clone()).collect();
    let before = recording.calls().len();
    let withdrawn = [ids[2].clone()];
    store
        .roll_back(&rollback(&withdrawn, &ids[2], &ids[1]))
        .unwrap();
    let puts: Vec<String> = recording.calls()[before..]
        .iter()
        .filter(|(name, _)| name.starts_with("put"))
        .map(|(_, key)| key.clone())
        .collect();
    let expected = [
        format!("gold/catalog/envs/prod/withdrawn/{}.json", ids[2]),
        "gold/catalog/envs/prod/latest".to_owned(),
    ];
    assert_eq!(puts, expected);
    assert_eq!(
        store.withdrawal("prod", &ids[2]).unwrap(),
        Some(marker(&ids[2], &ids[1]))
    );
    assert_eq!(store.latest("prod").unwrap().as_ref(), Some(&ids[1]));
}

#[test]
fn mg_req_0256_stale_rollback_marks_nothing() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let chain = publish_chain(&store);
    let ids: Vec<ManifestId> = chain.iter().map(|m| m.manifest_id().clone()).collect();
    let withdrawn = [ids[1].clone()];
    // The pointer names 3, not 2: the rollback lost, and writes nothing.
    let lost = store.roll_back(&rollback(&withdrawn, &ids[1], &ids[0]));
    assert!(
        matches!(lost, Err(CatalogError::Conflict { .. })),
        "{lost:?}"
    );
    // A target that is not stored is refused before any marker.
    let missing = manifest_id('9');
    let refused = store.roll_back(&rollback(&withdrawn, &ids[2], &missing));
    assert!(
        matches!(refused, Err(CatalogError::NotFound { .. })),
        "{refused:?}"
    );
    assert_eq!(store.withdrawal("prod", &ids[1]).unwrap(), None);
    assert_eq!(store.latest("prod").unwrap().as_ref(), Some(&ids[2]));
}

#[test]
fn mg_req_0256_malformed_marker_is_refused() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let id = manifest_id('1');
    let path = format!("/gold/catalog/envs/prod/withdrawn/{id}.json");
    fs.create_dir_all(Path::new("/gold/catalog/envs/prod/withdrawn"))
        .unwrap();
    fs.write(Path::new(&path), br#"{"manifest_id":"x"}"#)
        .unwrap();
    let error = store.withdrawal("prod", &id).unwrap_err();
    // Paths compare by component, so `/` and `\` are the same separator on Windows.
    assert!(
        matches!(&error, CatalogError::MalformedWithdrawal { key } if Path::new(key) == Path::new(&path)),
        "{error:?}"
    );
}
