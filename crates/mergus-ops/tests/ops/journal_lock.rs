//! MG-REQ-1102.4 and .6: recovery and a run that finishes at the same time.

#[cfg(test)]
use crate::common;

use std::path::{Path, PathBuf};

use common::{FILES, NOW, RUN, database, settings, started, temp_root};
use mergus_ops::{Journal, LineKind, recover};
use mergus_ports::{Entry, FileLock, FileSystem, PortError, Timestamp};

const OTHER: &str = "0af7651916cd43dd8448eb211c80319c";
const AT: &str = "2026-11-22T23:15:14.000Z";

/// The real file system, where the journal at `journal` is loaded and deleted by its owner
/// just before recovery takes its lock.
#[cfg(test)]
struct Finishing {
    journal: PathBuf,
}

#[cfg(test)]
impl FileSystem for Finishing {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        FILES.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        FILES.write(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        FILES.remove_file(path)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        FILES.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        FILES.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        FILES.exists(path)
    }
    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        FILES.entry(path)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        if path == self.journal.with_extension("lock") {
            FILES.remove_file(&self.journal)?;
        }
        FILES.lock(path)
    }
}

#[test]
fn mg_req_1102_journal_loaded_meanwhile_is_not_kept() {
    // MG-REQ-1102.4 and .6: a journal its owner loaded and deleted between the listing and
    // the lock is neither loaded nor kept, and the lock file recovery created goes.
    let root = temp_root("finishing");
    let settings = settings(&root);
    let mut journal = Journal::create(&FILES, &settings, OTHER, None).unwrap();
    journal
        .append(LineKind::Event, &started(OTHER, AT))
        .unwrap();
    let path = journal.close();
    let files = Finishing {
        journal: path.clone(),
    };
    let now = Timestamp::from_unix_nanos(NOW);
    let recovery = recover(&database(&root), &files, &settings, RUN, now).unwrap();
    assert!(recovery.loaded.is_empty() && recovery.skipped.is_empty());
    assert!(recovery.kept.is_empty(), "{:?}", recovery.kept);
    assert!(!FILES.exists(&settings.journal_lock(OTHER)).unwrap());
}
