//! MG-REQ-1054: `mergus audit verify` finds every manifest that breaks the chain of an
//! environment.

use std::path::{Path, PathBuf};

use mergus_catalog::{ManifestId, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::{
    Catalog, DocumentId, Freshness, Health, HealthStatus, MergusManifest, Pin, PinKind, Quality,
    QualityStatus, Table, TableLevel,
};
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};
use serde_json::Value;

use super::super::FileOps;
use super::{command, findings};
use crate::tests::ROOT;

/// The published documents of the manifest part of the test.
const GOLD: &str = "/work/sales/mergus/published";

/// The manifests of `prod` in [`GOLD`]: a chain of `count`, published through the pointer.
fn publish_chain(files: &SimFileSystem, count: u8) -> Vec<(ManifestId, Vec<u8>)> {
    let store = crate::tests::store_of(files);
    // A catalog written by this binary carries its state version (MG-REQ-1541.1).
    store.mark_state().unwrap();
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let mut previous: Option<(ManifestId, String)> = None;
    let mut published = Vec::new();
    for digit in 1..=count {
        let id = ManifestId::parse(&digit.to_string().repeat(32)).unwrap();
        let body = manifest(&id, previous.as_ref().map(|(id, _)| id));
        let sealed = seal(body, previous.as_ref().map(|(_, hash)| hash.as_str())).unwrap();
        store
            .publish(&Publication {
                schema: (digit == 1).then_some(&b"{}"[..]),
                state: b"{}",
                manifest: &sealed,
                moved_at: Timestamp::from_unix_nanos(0),
                clock: &clock,
            })
            .unwrap();
        published.push((id.clone(), sealed.bytes().to_vec()));
        previous = Some((id, sealed.hash().to_owned()));
    }
    published
}

/// A manifest of `prod` without its hashes, naming its predecessor.
fn manifest(id: &ManifestId, previous: Option<&ManifestId>) -> MergusManifest {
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
        mergus_version: "0.6.0".to_owned(),
        source_commit: None,
        previous_hash: None,
        hash: String::new(),
    }
}

/// The path of the file of the manifest `id` under [`GOLD`], found by its name.
fn manifest_file(files: &dyn FileSystem, id: &ManifestId) -> PathBuf {
    let name = format!("{}.json", id.as_str());
    let mut pending = vec![PathBuf::from(GOLD)];
    while let Some(dir) = pending.pop() {
        for entry in files.list_dir(&dir).unwrap_or_default() {
            if entry.file_name().is_some_and(|file| file == name.as_str()) {
                return entry;
            }
            pending.push(entry);
        }
    }
    panic!("no file for the manifest {id}");
}

/// The part of MG-REQ-1054 about the manifest chain of `prod`.
pub(super) fn detect_tampering(files: &SimFileSystem, ops: &FileOps) {
    let verify = |args: &[&str]| command(files, &[&["audit", "verify"], args].concat(), (ops, 1));
    let toml = format!(
        "{}\
         [environments.staging]\nwarehouse = {{ location = \"/staging\" }}\n",
        crate::tests::PROJECT
    );
    files
        .write(&Path::new(ROOT).join("code/project.toml"), toml.as_bytes())
        .unwrap();
    let published = publish_chain(files, 3);
    let clean = verify(&[]);
    assert_eq!(clean.exit, 0, "{clean:?}");
    assert_eq!(
        clean.stdout,
        "audit: 3 entries\nmanifests prod: 3 manifests\n"
    );
    let staging = verify(&["--env", "staging"]);
    assert_eq!(
        staging.stdout,
        "audit: 3 entries\nmanifests staging: 0 manifests\n"
    );

    // An edit of the second manifest.
    let (second, bytes) = &published[1];
    let path = tamper(files, second, bytes);
    let outcome = verify(&["--json"]);
    assert_eq!(outcome.exit, 6, "{outcome:?}");
    let found = findings(&outcome);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "MG-1016");
    assert!(found[0].1.contains(second.as_str()), "{found:?}");
    files.write(&path, bytes).unwrap();
    every_broken_manifest_is_reported(files, ops, &published);
}

/// Changes a member of the manifest `id`, stored as `bytes`, without its hash; returns its
/// file.
fn tamper(files: &SimFileSystem, id: &ManifestId, bytes: &[u8]) -> PathBuf {
    let path = manifest_file(files, id);
    let mut changed: Value = serde_json::from_slice(bytes).unwrap();
    changed["mergus_version"] = Value::String("9.9.9".to_owned());
    files
        .write(&path, mergus_contracts::canonical_json(&changed).as_bytes())
        .unwrap();
    path
}

/// Two edited manifests of one chain are both reported; the walk stops at a missing one.
fn every_broken_manifest_is_reported(
    files: &SimFileSystem,
    ops: &FileOps,
    published: &[(ManifestId, Vec<u8>)],
) {
    let (first, first_bytes) = &published[0];
    let (third, third_bytes) = &published[2];
    let paths = [
        tamper(files, third, third_bytes),
        tamper(files, first, first_bytes),
    ];
    let found = findings(&command(files, &["audit", "verify", "--json"], (ops, 1)));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|(code, _)| code == "MG-1016"), "{found:?}");
    assert!(found[0].1.contains(third.as_str()), "{found:?}");
    assert!(found[1].1.contains(first.as_str()), "{found:?}");
    files.write(&paths[0], third_bytes).unwrap();

    // A deletion of the first manifest.
    files.remove_file(&paths[1]).unwrap();
    let found = findings(&command(files, &["audit", "verify", "--json"], (ops, 1)));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "MG-1016");
    assert!(found[0].1.contains(first.as_str()), "{found:?}");
}

/// A DuckLake table at level A, pinned to snapshot 7.
fn table() -> Table {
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
