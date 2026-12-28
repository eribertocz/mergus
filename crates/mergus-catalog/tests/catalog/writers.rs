//! Exactly one concurrent writer publishes; the other loses with a conflict and moves
//! nothing (MG-REQ-0147).

#[cfg(test)]
use crate::common;

use std::path::{Path, PathBuf};

use common::{manifest, manifest_id, objects};
use mergus_catalog::{CatalogError, CatalogStore, Publication, Sealed, seal};
use mergus_ports::{FileLock, FileSystem, Message, ObjectStore, PortError, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimObjectStore};

/// The directory of the pointer of `prod` under the gold `/gold` of a local disk.
const DIRECTORY: &str = "/gold/catalog/envs/prod";

/// The key of the pointer of `prod` in the object store `gold`.
const KEY: &str = "gold/catalog/envs/prod/latest";

/// The helpers that unwrap.
#[cfg(test)]
mod support {
    use super::*;

    pub fn clock() -> SimClock {
        SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default())
    }

    pub fn sealed(digit: char) -> Sealed {
        seal(manifest(&manifest_id(digit), None), None).unwrap()
    }

    pub fn publication<'p>(manifest: &'p Sealed, clock: &'p SimClock) -> Publication<'p> {
        Publication {
            schema: Some(b"schema"),
            state: b"state",
            manifest,
            moved_at: Timestamp::from_unix_nanos(1_795_000_000_123_456_789),
            clock,
        }
    }

    pub fn assert_lost(result: Result<(), CatalogError>) {
        let error = result.unwrap_err();
        assert!(
            matches!(&error, CatalogError::Conflict { environment } if environment == "prod"),
            "{error:?}"
        );
        assert_eq!(error.code(), Some("MG-0201"));
    }
}

use support::{assert_lost, clock, publication, sealed};

#[test]
fn mg_req_0147_lock_exhaustion_is_conflict() {
    // Another writer holds the lock of the pointer for longer than this one waits: this one
    // loses with a conflict, so it ends with exit code 4, and the pointer stays absent.
    let fs = SimFileSystem::new();
    fs.create_dir_all(Path::new(DIRECTORY)).unwrap();
    let _rival = fs
        .lock(&Path::new(DIRECTORY).join(".latest.lock"))
        .unwrap()
        .unwrap();
    let clock = clock();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let manifest = sealed('1');
    assert_lost(store.publish(&publication(&manifest, &clock)));
    assert_eq!(store.latest("prod").unwrap(), None);
}

/// A file system whose next rename moves the file and then reports a failure, as a failed
/// flush of the directory after the rename does.
struct FailsAfterRename<'a>(&'a SimFileSystem);

impl FileSystem for FailsAfterRename<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.0.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.0.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.0.write_new(path, contents)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.0.lock(path)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.0.remove_file(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.0.rename(from, to)?;
        Err(PortError::Failed(Message::said(
            "the directory could not be flushed",
        )))
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.0.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.0.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.0.exists(path)
    }
}

/// An object store whose conditional put of a pointer stores it and then reports a failure.
struct FailsAfterPut<'a>(&'a SimObjectStore);

impl ObjectStore for FailsAfterPut<'_> {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.0.get(key)
    }
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.0.put(key, bytes)
    }
    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        self.0.put_if(key, bytes, expected)?;
        if key == KEY {
            return Err(PortError::Failed(Message::said("the answer was lost")));
        }
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.0.delete(key)
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        self.0.list(prefix)
    }
}

#[test]
fn mg_req_0147_one_concurrent_writer_publishes() {
    // The swap moves the pointer and then reports an error: the publication reads the
    // pointer again and succeeds, since it names its manifest. A rival that started from the
    // same previous manifest then loses, so exactly one writer publishes.
    let clock = clock();
    let first = sealed('1');
    let rival = sealed('2');

    let fs = SimFileSystem::new();
    let failing = FailsAfterRename(&fs);
    CatalogStore::local(&failing, Path::new("/gold"))
        .publish(&publication(&first, &clock))
        .unwrap();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    assert_eq!(
        store.latest("prod").unwrap().as_ref(),
        Some(first.manifest_id())
    );
    assert_lost(store.publish(&publication(&rival, &clock)));
    assert_eq!(
        store.latest("prod").unwrap().as_ref(),
        Some(first.manifest_id())
    );

    let objects = objects();
    let failing = FailsAfterPut(&objects);
    CatalogStore::object(&failing, "gold")
        .publish(&publication(&first, &clock))
        .unwrap();
    let store = CatalogStore::object(&objects, "gold");
    assert_eq!(
        store.latest("prod").unwrap().as_ref(),
        Some(first.manifest_id())
    );
    assert_lost(store.publish(&publication(&rival, &clock)));
    assert!(objects.get(KEY).is_ok());
}

#[test]
fn mg_req_0147_swap_error_with_another_pointer_still_fails() {
    // The swap reports an error and the pointer does not name this manifest: the error
    // stays an error of the store, never a success.
    let clock = clock();
    let fs = SimFileSystem::new();
    fs.crash_before_next_rename();
    let manifest = sealed('1');
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let error = store.publish(&publication(&manifest, &clock)).unwrap_err();
    assert!(matches!(error, CatalogError::Port { .. }), "{error:?}");
    assert_eq!(store.latest("prod").unwrap(), None);
}
