//! The pending record of a publication under way: written atomically before the data
//! commit, read back by the next run, deleted when the pointer moves (MG-REQ-0902.2,
//! MG-REQ-0246).

#[cfg(test)]
mod common;

use std::path::Path;

use common::{Recording, manifest, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, Pending, Publication, seal};
use mergus_ports::real::RealClock;
use mergus_ports::{FileSystem, ObjectStore, Timestamp};
use mergus_sim::SimFileSystem;

/// The pending record of `prod` under the gold `/gold` of a local disk.
const RECORD: &str = "/gold/catalog/envs/prod/pending";

fn record(manifest: Option<char>) -> Pending {
    let id = manifest.map(manifest_id);
    let tables = ["gold.b", "gold.a", "gold.b"].map(str::to_owned);
    Pending::new("0af7651916cd43dd8448eb211c80319c", id.as_ref(), tables)
}

#[test]
fn mg_req_0902_pending_record_is_written_atomically() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let store = CatalogStore::local(&recording, Path::new("/gold"));
    assert_eq!(store.pending("prod").unwrap(), None);
    store
        .write_pending(&RealClock::new(), "prod", &record(None))
        .unwrap();
    let bytes = fs.read(Path::new(RECORD)).unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        r#"{"manifest_id":null,"run_id":"0af7651916cd43dd8448eb211c80319c","tables":["gold.a","gold.b"]}"#
    );
    // A temporary file starting with `.`, renamed onto the record (MG-REQ-0246.1).
    let calls: Vec<_> = recording
        .calls()
        .into_iter()
        .filter(|(name, _)| ["write", "rename"].contains(&name.as_str()))
        .map(|(name, path)| format!("{name} {}", path.display()))
        .collect();
    assert_eq!(
        calls,
        [
            "write /gold/catalog/envs/prod/.pending.tmp".to_owned(),
            format!("rename {RECORD}"),
        ]
    );
    store
        .write_pending(&RealClock::new(), "prod", &record(Some('1')))
        .unwrap();
    assert_eq!(store.pending("prod").unwrap(), Some(record(Some('1'))));
    assert_eq!(store.pending("test").unwrap(), None);
}

#[test]
fn mg_req_0902_pending_record_on_an_object_store() {
    let objects = objects();
    let store = CatalogStore::object(&objects, "lake/gold");
    store
        .write_pending(&RealClock::new(), "prod", &record(Some('2')))
        .unwrap();
    let bytes = objects.get("lake/gold/catalog/envs/prod/pending").unwrap();
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains(r#""manifest_id":"2222"#)
    );
    assert_eq!(store.pending("prod").unwrap(), Some(record(Some('2'))));
}

#[test]
fn mg_req_0902_malformed_pending_record_is_refused() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    fs.create_dir_all(Path::new("/gold/catalog/envs/prod"))
        .unwrap();
    for bytes in [
        "[]",
        r#"{"run_id":"r","tables":[]}"#,
        r#"{"run_id":"r","manifest_id":"x","tables":[]}"#,
        r#"{"run_id":"r","manifest_id":null,"tables":[1]}"#,
        r#"{"run_id":"r","manifest_id":null,"tables":[],"more":1}"#,
    ] {
        fs.write(Path::new(RECORD), bytes.as_bytes()).unwrap();
        let error = store.pending("prod").unwrap_err();
        assert!(
            matches!(&error, CatalogError::MalformedPending { key } if key == RECORD),
            "{bytes}: {error:?}"
        );
        assert_eq!(error.code(), None);
    }
}

#[test]
fn mg_req_0902_pointer_move_deletes_the_pending_record() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let clock = RealClock::new();
    store
        .write_pending(&RealClock::new(), "prod", &record(None))
        .unwrap();
    let id = manifest_id('1');
    let sealed = seal(manifest(&id, None), None).unwrap();
    let publication = Publication {
        schema: Some(b"schema"),
        state: b"state",
        manifest: &sealed,
        moved_at: Timestamp::from_unix_nanos(1_795_000_000_123_456_789),
        clock: &clock,
    };
    store.publish(&publication).unwrap();
    assert_eq!(store.latest("prod").unwrap(), Some(id));
    assert_eq!(store.pending("prod").unwrap(), None);
    assert!(!fs.exists(Path::new(RECORD)).unwrap());
}
