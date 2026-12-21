//! MG-REQ-1541: the state version of a catalog root and of its pending records, and the
//! files that bring 0.8 state to it (MG-REQ-1552.1).

#![cfg(test)]

use crate::common;

use std::path::{Path, PathBuf};

use common::{manifest_id, objects};
use mergus_catalog::{
    CatalogError, CatalogStore, Pending, STATE_VERSION, StateFound, marker, parse_marker,
    read_marker, write_marker,
};
use mergus_ports::{FileSystem, ObjectStore};
use mergus_sim::SimFileSystem;

const RUN: &str = "0af7651916cd43dd8448eb211c80319c";

/// A pending record as 0.8 wrote it: no `state_version`.
const RECORD_0_8: &str =
    r#"{"manifest_id":"1111111111111111111111111111111a","run_id":"r08","tables":["gold.a"]}"#;

fn path(parts: &[&str]) -> PathBuf {
    parts
        .iter()
        .fold(PathBuf::from("/gold"), |path, part| path.join(part))
}

/// A catalog root under `/gold` with a manifest written by 0.8 and its pending record.
fn catalog_0_8(fs: &SimFileSystem) {
    let manifest = path(&["catalog", "manifests", "m.json"]);
    fs.create_dir_all(manifest.parent().unwrap()).unwrap();
    fs.write(&manifest, b"{}").unwrap();
    let record = path(&["catalog", "envs", "prod", "pending", "r08.json"]);
    fs.create_dir_all(record.parent().unwrap()).unwrap();
    fs.write(&record, RECORD_0_8.as_bytes()).unwrap();
}

#[test]
fn mg_req_1541_marker_carries_the_state_version() {
    assert_eq!(STATE_VERSION, 1);
    assert_eq!(marker(1), br#"{"state_version":1}"#);
    assert_eq!(parse_marker(br#"{"state_version":3}"#), Some(3));
    for bad in [
        "{}",
        r#"{"state_version":0}"#,
        r#"{"state_version":"1"}"#,
        "[1]",
    ] {
        assert_eq!(parse_marker(bad.as_bytes()), None, "{bad}");
    }
    let fs = SimFileSystem::new();
    let dir = Path::new("/project/.mergus");
    assert_eq!(read_marker(&fs, dir).unwrap(), None);
    write_marker(&fs, dir, STATE_VERSION).unwrap();
    assert_eq!(read_marker(&fs, dir).unwrap(), Some(STATE_VERSION));
    fs.write(&dir.join("state_version"), b"nope").unwrap();
    assert!(matches!(
        read_marker(&fs, dir),
        Err(CatalogError::MalformedStateVersion { .. })
    ));
}

#[test]
fn mg_req_1541_catalog_root_state_is_checked() {
    // A root that holds nothing is fresh; its first marking writes the marker.
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    assert_eq!(store.state_version().unwrap(), StateFound::Fresh);
    store.check_state().unwrap();
    store.mark_state().unwrap();
    assert_eq!(store.state_version().unwrap(), StateFound::Version(1));
    assert_eq!(
        fs.read(&path(&["catalog", "state_version"])).unwrap(),
        br#"{"state_version":1}"#
    );

    // A root that holds state and no marker was written by 0.8: version 0, MG-1504.
    let fs = SimFileSystem::new();
    catalog_0_8(&fs);
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    assert_eq!(store.state_version().unwrap(), StateFound::Version(0));
    let error = store.check_state().unwrap_err();
    assert_eq!(error.code(), Some("MG-1504"));
    assert!(error.to_string().contains("state version 0"), "{error}");
    assert_eq!(store.mark_state().unwrap_err().code(), Some("MG-1504"));

    // A newer marker is refused with MG-1501.
    store
        .put_raw(
            &path(&["catalog", "state_version"]).display().to_string(),
            &marker(2),
        )
        .unwrap();
    let error = store.check_state().unwrap_err();
    assert_eq!(error.code(), Some("MG-1501"));
}

#[test]
fn mg_req_1541_pending_record_carries_the_state_version() {
    let fs = SimFileSystem::new();
    catalog_0_8(&fs);
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    // A record of 0.8 is older state: MG-1504, not a malformed record.
    let error = store.pending("prod").unwrap_err();
    assert_eq!(error.code(), Some("MG-1504"), "{error:?}");
    assert_eq!(
        store.read_pending("prod", "r08").unwrap_err().code(),
        Some("MG-1504")
    );
    // A record of a newer state version: MG-1501.
    let record = path(&["catalog", "envs", "prod", "pending", "r08.json"]);
    let newer = r#"{"manifest_id":null,"run_id":"r08","state_version":2,"tables":[]}"#;
    fs.write(&record, newer.as_bytes()).unwrap();
    assert_eq!(store.pending("prod").unwrap_err().code(), Some("MG-1501"));
    // A record written now carries the state version and is read back.
    fs.remove_file(&record).unwrap();
    let written = Pending::new(RUN, Some(&manifest_id('2')), ["gold.a".to_owned()]);
    store.write_pending("prod", &written).unwrap();
    assert_eq!(store.pending("prod").unwrap(), [written]);
}

#[test]
fn mg_req_1552_catalog_migration_rewrites_records_and_marks_last() {
    let fs = SimFileSystem::new();
    catalog_0_8(&fs);
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let manifest = fs.read(&path(&["catalog", "manifests", "m.json"])).unwrap();
    let rewrites = store.migration(&["prod".to_owned()]).unwrap();
    let keys: Vec<&str> = rewrites
        .iter()
        .map(|rewrite| rewrite.key.as_str())
        .collect();
    let record = path(&["catalog", "envs", "prod", "pending", "r08.json"]);
    let marker_path = path(&["catalog", "state_version"]);
    assert_eq!(
        keys,
        [
            record.display().to_string(),
            marker_path.display().to_string()
        ]
    );
    assert_eq!(rewrites[0].before.as_deref(), Some(RECORD_0_8.as_bytes()));
    assert_eq!(rewrites[1].before, None);
    for rewrite in &rewrites {
        store.put_raw(&rewrite.key, &rewrite.after).unwrap();
    }
    assert_eq!(store.check_state(), Ok(()));
    let records = store.pending("prod").unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].tables, ["gold.a"]);
    // Manifests are never rewritten (MG-REQ-0245), and a migrated root needs nothing more.
    assert_eq!(
        fs.read(&path(&["catalog", "manifests", "m.json"])).unwrap(),
        manifest
    );
    assert_eq!(store.migration(&["prod".to_owned()]).unwrap(), []);
    // A fresh root needs nothing either.
    let empty = SimFileSystem::new();
    let fresh = CatalogStore::local(&empty, Path::new("/gold"));
    assert_eq!(fresh.migration(&["prod".to_owned()]).unwrap(), []);
}

#[test]
fn mg_req_1541_object_store_catalog_root_is_checked() {
    let objects = objects();
    let store = CatalogStore::object(&objects, "lake/gold");
    assert_eq!(store.state_version().unwrap(), StateFound::Fresh);
    objects
        .put("lake/gold/catalog/manifests/m.json", b"{}")
        .unwrap();
    assert_eq!(store.state_version().unwrap(), StateFound::Version(0));
    objects
        .put("lake/gold/catalog/state_version", &marker(1))
        .unwrap();
    store.check_state().unwrap();
}
