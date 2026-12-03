//! The pending records of publications under way or failed: one per run, written atomically
//! before the data commit under a lock of its own (MG-REQ-0902.2, MG-REQ-0902.3,
//! MG-REQ-0246).

#[cfg(test)]
mod common;

use std::path::{Path, PathBuf};

use common::{Recording, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, Pending};
use mergus_ports::{FileSystem, ObjectStore};
use mergus_sim::SimFileSystem;

const RUN: &str = "0af7651916cd43dd8448eb211c80319c";
const OTHER: &str = "1bf7651916cd43dd8448eb211c80319c";

/// The path of `name` in the pending directory of `prod` under the gold `/gold`, joined as
/// the store joins it.
fn pending(name: &str) -> PathBuf {
    ["catalog", "envs", "prod", "pending", name]
        .iter()
        .fold(PathBuf::from("/gold"), |path, part| path.join(part))
}

fn record(run: &str, manifest: Option<char>) -> Pending {
    let id = manifest.map(manifest_id);
    let tables = ["gold.b", "gold.a", "gold.b"].map(str::to_owned);
    Pending::new(run, id.as_ref(), tables)
}

#[test]
fn mg_req_0902_pending_record_is_written_atomically() {
    let fs = SimFileSystem::new();
    let recording = Recording::new(&fs);
    let store = CatalogStore::local(&recording, Path::new("/gold"));
    assert_eq!(store.pending("prod").unwrap(), []);
    store.write_pending("prod", &record(RUN, None)).unwrap();
    let path = pending(&format!("{RUN}.json"));
    let bytes = fs.read(&path).unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        format!(r#"{{"manifest_id":null,"run_id":"{RUN}","tables":["gold.a","gold.b"]}}"#)
    );
    // A temporary file of its own, starting with `.`, renamed onto the record.
    let calls: Vec<_> = recording
        .calls()
        .into_iter()
        .filter(|(name, _)| ["write", "rename"].contains(&name.as_str()))
        .collect();
    let temporary = pending(&format!(".{RUN}.json.tmp"));
    assert_eq!(
        calls,
        [("write".to_owned(), temporary), ("rename".to_owned(), path)]
    );
    store
        .write_pending("prod", &record(RUN, Some('1')))
        .unwrap();
    store.write_pending("prod", &record(OTHER, None)).unwrap();
    let records = store.pending("prod").unwrap();
    assert_eq!(records, [record(RUN, Some('1')), record(OTHER, None)]);
    assert_eq!(store.pending("test").unwrap(), []);

    store.remove_pending("prod", RUN).unwrap();
    store.remove_pending("prod", RUN).unwrap();
    assert_eq!(store.pending("prod").unwrap(), [record(OTHER, None)]);
}

#[test]
fn mg_req_0902_pending_lock_is_held_by_one_run() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let held = store.lock_pending("prod", RUN).unwrap();
    assert!(held.is_some());
    assert!(store.lock_pending("prod", RUN).unwrap().is_none());
    assert!(store.lock_pending("prod", OTHER).unwrap().is_some());
    drop(held);
    assert!(store.lock_pending("prod", RUN).unwrap().is_some());
    // The lock file is not a record.
    assert_eq!(store.pending("prod").unwrap(), []);
}

#[test]
fn mg_req_0902_pending_record_on_an_object_store() {
    let objects = objects();
    let store = CatalogStore::object(&objects, "lake/gold");
    store
        .write_pending("prod", &record(RUN, Some('2')))
        .unwrap();
    let key = format!("lake/gold/catalog/envs/prod/pending/{RUN}.json");
    let bytes = objects.get(&key).unwrap();
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains(r#""manifest_id":"2222"#)
    );
    assert_eq!(store.pending("prod").unwrap(), [record(RUN, Some('2'))]);
    // An object store has no lock: no run can take another's record.
    assert!(store.lock_pending("prod", RUN).unwrap().is_none());
    store.remove_pending("prod", RUN).unwrap();
    assert_eq!(store.pending("prod").unwrap(), []);
}

#[test]
fn mg_req_0902_malformed_pending_record_is_refused() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let path = pending(&format!("{RUN}.json"));
    fs.create_dir_all(path.parent().unwrap()).unwrap();
    for bytes in [
        "[]",
        r#"{"run_id":"r","tables":[]}"#,
        r#"{"run_id":"r","manifest_id":"x","tables":[]}"#,
        r#"{"run_id":"r","manifest_id":null,"tables":[1]}"#,
        r#"{"run_id":"r","manifest_id":null,"tables":[],"more":1}"#,
    ] {
        fs.write(&path, bytes.as_bytes()).unwrap();
        let error = store.pending("prod").unwrap_err();
        let shown = path.display().to_string();
        assert!(
            matches!(&error, CatalogError::MalformedPending { key } if *key == shown),
            "{bytes}: {error:?}"
        );
        assert_eq!(error.code(), None);
    }
}
