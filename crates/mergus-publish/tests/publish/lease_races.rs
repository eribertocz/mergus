//! MG-REQ-0734: a lease another writer races for, and a lease that cannot be removed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use mergus_catalog::CatalogStore;
use mergus_ports::{
    FileLock, FileSystem, Message, Operation, Place, PortError, PortName, SeekRead, Timestamp,
};
use mergus_publish::{LEASE_HELD, LeaseError, Taker, acquire};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};

/// The simulated file system, where, when `racing`, another writer comes and goes on the
/// lease: each second of three reads of it finds a file, the first none, the third the lease
/// of that writer if it `left` one; and where removing the lease fails.
#[cfg(test)]
struct Racing<'a> {
    inner: &'a SimFileSystem,
    racing: bool,
    left: Option<Vec<u8>>,
    reads: AtomicUsize,
}

#[cfg(test)]
fn is_lease(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == ".lease")
}

#[cfg(test)]
impl FileSystem for Racing<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        if !self.racing || !is_lease(path) {
            return self.inner.read(path);
        }
        match (self.reads.fetch_add(1, Ordering::SeqCst) % 3, &self.left) {
            (1, _) => Ok(b"{}".to_vec()),
            (2, Some(lease)) => Ok(lease.clone()),
            _ => Err(PortError::NotFound(Place::new(
                PortName::FileSystem,
                Operation::Read,
                path.display().to_string(),
            ))),
        }
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn std::io::Write + Send>, PortError> {
        self.inner.create(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        if is_lease(path) {
            return Err(PortError::Failed(Message::said(
                "simulated removal failure",
            )));
        }
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename(from, to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

#[cfg(test)]
fn taker() -> Taker {
    Taker {
        run_id: "a1".to_owned(),
        command: "run".to_owned(),
        host: "alpha".to_owned(),
        project: PathBuf::from("/project"),
        work: PathBuf::from("/work"),
        pid: 77,
    }
}

#[cfg(test)]
fn clock() -> SimClock {
    SimClock::new(
        7,
        Timestamp::from_unix_nanos(1_800_000_000_000_000_000),
        ClockFaults::default(),
    )
}

#[test]
fn mg_req_0734_a_raced_lease_is_tried_once_more_then_refused() {
    let files = SimFileSystem::new();
    let racing = Racing {
        inner: &files,
        racing: true,
        left: None,
        reads: AtomicUsize::new(0),
    };
    let clock = clock();
    let store = CatalogStore::local(&racing, Path::new("/gold"));
    // Each attempt finds no lease, has its write refused, and finds none again.
    let refused = acquire(store, (&racing, &|_| false), &clock, "prod", taker());
    let Err(error @ LeaseError::Contended { .. }) = refused else {
        panic!("taken: {refused:?}", refused = refused.is_ok());
    };
    assert_eq!(error.code(), Some(LEASE_HELD));
    assert_eq!(racing.reads.load(Ordering::SeqCst), 6, "two attempts");
}

#[test]
fn mg_req_0734_a_lease_that_cannot_be_removed_keeps_the_catalog_error() {
    let files = SimFileSystem::new();
    let clock = clock();
    let held = acquire(
        CatalogStore::local(&files, Path::new("/gold")),
        (&files, &|_| false),
        &clock,
        "prod",
        taker(),
    )
    .unwrap();
    let detached = held.detach();
    // The lease is still there for the removal, which the file system refuses.
    let failing = Racing {
        inner: &files,
        racing: false,
        left: None,
        reads: AtomicUsize::new(0),
    };
    let store = CatalogStore::local(&failing, Path::new("/gold"));
    let error = detached.release(&store, &clock).unwrap_err();
    assert!(matches!(error, LeaseError::Catalog(_)), "{error:?}");
    assert_eq!(error.code(), None, "not MG-0714");
    assert!(
        files
            .exists(Path::new("/gold/catalog/envs/prod/.lease"))
            .unwrap()
    );
}

#[test]
fn mg_req_0734_5_the_writer_that_wins_the_race_is_named() {
    let files = SimFileSystem::new();
    let clock = clock();
    let winner = Taker {
        run_id: "b2".to_owned(),
        ..taker()
    };
    let gold = CatalogStore::local(&files, Path::new("/gold"));
    let held = acquire(gold, (&files, &|_| false), &clock, "prod", winner).unwrap();
    let left = files.read(Path::new("/gold/catalog/envs/prod/.lease"));
    drop(held);
    let racing = Racing {
        inner: &files,
        racing: true,
        left: Some(left.unwrap()),
        reads: AtomicUsize::new(0),
    };
    let store = CatalogStore::local(&racing, Path::new("/gold"));
    let refused = acquire(store, (&racing, &|_| false), &clock, "prod", taker());
    let Err(LeaseError::Held { run_id, .. }) = refused else {
        panic!("taken: {refused:?}", refused = refused.is_ok());
    };
    assert_eq!(run_id, "b2");
    assert_eq!(racing.reads.load(Ordering::SeqCst), 3, "one attempt");
}
