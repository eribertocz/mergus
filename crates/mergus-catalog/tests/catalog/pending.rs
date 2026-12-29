//! The pending records of publications under way or failed: one per run, written atomically
//! before the data commit under a lock of its own (MG-REQ-0902.2, MG-REQ-0902.3,
//! MG-REQ-0246).

#[cfg(test)]
use crate::common;

use std::path::{Path, PathBuf};

use common::{Recording, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, Pending};
use mergus_ports::{FileLock, FileSystem, Message, ObjectStore, PortError};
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
        format!(
            r#"{{"manifest_id":null,"run_id":"{RUN}","state_version":2,"tables":["gold.a","gold.b"]}}"#
        )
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
        r#"{"state_version":2,"run_id":"r","tables":[]}"#,
        r#"{"state_version":2,"run_id":"r","manifest_id":"x","tables":[]}"#,
        r#"{"state_version":2,"run_id":"r","manifest_id":null,"tables":[1]}"#,
        r#"{"state_version":2,"run_id":"r","manifest_id":null,"tables":[],"more":1}"#,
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

/// A file system on which the run that wrote `vanish` deletes it right after this one lists
/// the pending directory, and on which reading `broken` fails.
struct Vanishing<'a> {
    inner: &'a SimFileSystem,
    vanish: PathBuf,
    broken: Option<PathBuf>,
}

impl FileSystem for Vanishing<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        if self.broken.as_deref() == Some(path) {
            return Err(PortError::Failed(Message::said("disk error")));
        }
        self.inner.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write_new(path, contents)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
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
        let listed = self.inner.list_dir(path)?;
        self.inner.remove_file(&self.vanish).ok();
        Ok(listed)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

/// An object store on which the run that wrote `vanish` deletes it right after this one
/// lists the pending prefix.
struct VanishingObjects<'a> {
    inner: &'a dyn ObjectStore,
    vanish: String,
}

impl ObjectStore for VanishingObjects<'_> {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.inner.get(key)
    }
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.inner.put(key, bytes)
    }
    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.inner.delete(key)
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        let listed = self.inner.list(prefix)?;
        self.inner.delete(&self.vanish).ok();
        Ok(listed)
    }
}

#[test]
fn mg_req_0147_record_removed_between_listing_and_reading_is_skipped() {
    let fs = SimFileSystem::new();
    CatalogStore::local(&fs, Path::new("/gold"))
        .write_pending("prod", &record(RUN, None))
        .unwrap();
    CatalogStore::local(&fs, Path::new("/gold"))
        .write_pending("prod", &record(OTHER, Some('1')))
        .unwrap();
    let vanishing = Vanishing {
        inner: &fs,
        vanish: pending(&format!("{RUN}.json")),
        broken: None,
    };
    let store = CatalogStore::local(&vanishing, Path::new("/gold"));
    assert_eq!(store.pending("prod").unwrap(), [record(OTHER, Some('1'))]);

    let objects = objects();
    let plain = CatalogStore::object(&objects, "lake/gold");
    plain.write_pending("prod", &record(RUN, None)).unwrap();
    plain.write_pending("prod", &record(OTHER, None)).unwrap();
    let vanishing = VanishingObjects {
        inner: &objects,
        vanish: format!("lake/gold/catalog/envs/prod/pending/{OTHER}.json"),
    };
    let store = CatalogStore::object(&vanishing, "lake/gold");
    assert_eq!(store.pending("prod").unwrap(), [record(RUN, None)]);
}

#[test]
fn mg_req_0147_other_read_error_of_a_record_still_fails() {
    let fs = SimFileSystem::new();
    CatalogStore::local(&fs, Path::new("/gold"))
        .write_pending("prod", &record(RUN, None))
        .unwrap();
    let path = pending(&format!("{RUN}.json"));
    let broken = Vanishing {
        inner: &fs,
        vanish: pending("absent.json"),
        broken: Some(path.clone()),
    };
    let store = CatalogStore::local(&broken, Path::new("/gold"));
    let error = store.pending("prod").unwrap_err();
    let shown = path.display().to_string();
    assert!(
        matches!(&error, CatalogError::Port { key, .. } if *key == shown),
        "{error:?}"
    );
}
