//! A file system whose writes are crash points of a [`SimCrash`].

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_ports::{Entry, FileLock, FileSystem, PortError, SeekRead};

use super::SimCrash;
use crate::fault::CrashPoint;

/// A file system whose calls take the steps of a [`SimCrash`]; the calls that write are its
/// crash points. A stream from [`FileSystem::create`] takes one step when it is created.
pub struct CrashingFileSystem {
    inner: Arc<dyn FileSystem>,
    crash: Arc<SimCrash>,
}

impl CrashingFileSystem {
    /// Returns `inner`, whose calls take the steps of `crash`.
    #[must_use]
    pub fn new(inner: Arc<dyn FileSystem>, crash: Arc<SimCrash>) -> Self {
        Self { inner, crash }
    }

    fn enter(&self, operation: &str, path: &Path) -> Result<(), PortError> {
        self.crash
            .enter(&format!("{operation} `{}`", path.display()))
    }

    fn write_at<T>(
        &self,
        point: CrashPoint,
        operation: &str,
        path: &Path,
        call: impl FnOnce() -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        self.crash
            .write(point, &format!("{operation} `{}`", path.display()), call)
    }
}

impl FileSystem for CrashingFileSystem {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.enter("read", path)?;
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.enter("open", path)?;
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        self.write_at(CrashPoint::FileWrite, "create", path, || {
            self.inner.create(path)
        })
    }

    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileSync, "sync", path, || {
            self.inner.sync_file(path)
        })
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileWrite, "write", path, || {
            self.inner.write(path, contents)
        })
    }

    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileWrite, "append", path, || {
            self.inner.append(path, length, contents)
        })
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileWrite, "write", path, || {
            self.inner.write_new(path, contents)
        })
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.write_at(CrashPoint::FileLock, "lock", path, || self.inner.lock(path))
    }

    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.write_at(CrashPoint::FileLock, "lock", path, || {
            self.inner.lock_existing(path)
        })
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileRemove, "remove", path, || {
            self.inner.remove_file(path)
        })
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileRemove, "remove", path, || {
            self.inner.remove_dir_all(path)
        })
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileRename, "rename", from, || {
            self.inner.rename(from, to)
        })
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileRename, "rename", from, || {
            self.inner.rename_dir(from, to)
        })
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileCreateDirectory, "create", path, || {
            self.inner.create_dir_all(path)
        })
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        self.write_at(CrashPoint::FileCreateDirectory, "create", path, || {
            self.inner.create_private_dir(path)
        })
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.enter("list", path)?;
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.enter("check", path)?;
        self.inner.exists(path)
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, PortError> {
        self.enter("check", path)?;
        self.inner.canonicalize(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.enter("check", path)?;
        self.inner.entry(path)
    }
}
