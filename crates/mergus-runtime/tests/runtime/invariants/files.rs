//! The file system one run sees: the shared simulated one, whose calls take the steps of
//! the run's crash and wait for its turn, and whose rename onto a pointer can crash just
//! before or just after it moves.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mergus_ports::{FileLock, FileSystem, PortError, SeekRead};
use mergus_sim::{SimCrash, SimFileSystem};

use crate::invariants::turns::{Seat, Turn};

/// Where the process dies around the move of the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AroundPointer {
    Before,
    After,
}

/// One run's view of the shared file system.
pub struct RunFiles {
    inner: Arc<SimFileSystem>,
    crash: Arc<SimCrash>,
    seat: Option<Seat>,
    pointer: Option<AroundPointer>,
    armed: AtomicBool,
}

impl RunFiles {
    pub fn new(inner: &Arc<SimFileSystem>, crash: &Arc<SimCrash>, seat: Option<Seat>) -> Self {
        Self {
            inner: Arc::clone(inner),
            crash: Arc::clone(crash),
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

    fn enter(&self, operation: &str, path: &Path) -> Result<Option<Turn>, PortError> {
        let what = format!("{operation} {}", path.display());
        let turn = self.seat.as_ref().map(|seat| seat.turn(&what));
        self.crash.enter(&what)?;
        Ok(turn)
    }
}

impl FileSystem for RunFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let _turn = self.enter("read", path)?;
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let _turn = self.enter("open", path)?;
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let _turn = self.enter("create", path)?;
        self.inner.create(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let _turn = self.enter("write", path)?;
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let _turn = self.enter("write", path)?;
        self.inner.write_new(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        let _turn = self.enter("lock", path)?;
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.enter("remove", path)?;
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.enter("remove", path)?;
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let _turn = self.enter("rename", to)?;
        let pointer = to.file_name().is_some_and(|name| name == "latest");
        if pointer && self.armed.swap(false, Ordering::SeqCst) {
            match self.pointer {
                Some(AroundPointer::Before) => self.inner.crash_before_next_rename(),
                Some(AroundPointer::After) => self.inner.crash_after_next_rename(),
                None => {}
            }
        }
        self.inner.rename(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let _turn = self.enter("create", path)?;
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        let _turn = self.enter("list", path)?;
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        let _turn = self.enter("check", path)?;
        self.inner.exists(path)
    }
}
