//! The file system one run sees: the shared simulated one, whose writes are the crash points
//! of the run's crash, whose calls wait for the run's turn, and whose rename onto a pointer
//! can crash just before or just after it moves.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mergus_ports::{Entry, FileLock, FileSystem, PortError, SeekRead};
use mergus_sim::{CrashingFileSystem, SimCrash, SimFileSystem};

use crate::scenarios::turns::{Seat, Turn};

/// Where the process dies around the move of the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AroundPointer {
    Before,
    After,
}

/// One run's view of the shared file system.
pub struct RunFiles {
    shared: Arc<SimFileSystem>,
    inner: CrashingFileSystem,
    seat: Option<Seat>,
    pointer: Option<AroundPointer>,
    armed: AtomicBool,
}

impl RunFiles {
    pub fn new(shared: &Arc<SimFileSystem>, crash: &Arc<SimCrash>, seat: Option<Seat>) -> Self {
        Self {
            shared: Arc::clone(shared),
            inner: CrashingFileSystem::new(
                Arc::clone(shared) as Arc<dyn FileSystem>,
                Arc::clone(crash),
            ),
            seat,
            pointer: None,
            armed: AtomicBool::new(true),
        }
    }

    /// Makes the process die around the first move of a pointer.
    pub fn around_pointer(mut self, at: AroundPointer) -> Self {
        self.pointer = Some(at);
        self
    }

    fn turn(&self, operation: &str, path: &Path) -> Option<Turn> {
        let what = format!("{operation} {}", path.display());
        self.seat.as_ref().map(|seat| seat.turn(&what))
    }
}

impl FileSystem for RunFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let _turn = self.turn("read", path);
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let _turn = self.turn("open", path);
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let _turn = self.turn("create", path);
        self.inner.create(path)
    }

    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.turn("sync", path);
        self.inner.sync_file(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let _turn = self.turn("write", path);
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let _turn = self.turn("write", path);
        self.inner.write_new(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        let _turn = self.turn("lock", path);
        self.inner.lock(path)
    }

    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        let _turn = self.turn("lock", path);
        self.inner.lock_existing(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.turn("remove", path);
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.turn("remove", path);
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let _turn = self.turn("rename", to);
        let pointer = to.file_name().is_some_and(|name| name == "latest");
        if pointer && self.armed.swap(false, Ordering::SeqCst) {
            match self.pointer {
                Some(AroundPointer::Before) => self.shared.crash_before_next_rename(),
                Some(AroundPointer::After) => self.shared.crash_after_next_rename(),
                None => {}
            }
        }
        self.inner.rename(from, to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let _turn = self.turn("rename", to);
        self.inner.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.turn("create", path);
        self.inner.create_dir_all(path)
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.turn("create", path);
        self.inner.create_private_dir(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        let _turn = self.turn("list", path);
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        let _turn = self.turn("check", path);
        self.inner.exists(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        let _turn = self.turn("check", path);
        self.inner.entry(path)
    }
}
