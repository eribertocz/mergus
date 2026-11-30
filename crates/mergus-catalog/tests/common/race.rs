//! Ports on which a rival publication moves the pointer at the worst moment.

use std::path::{Path, PathBuf};

use mergus_ports::{FileLock, FileSystem, ObjectStore, PortError};
use mergus_sim::SimFileSystem;

/// A file system on which a rival publication moves the pointer just as this one takes its
/// lock.
pub struct RacingFiles<'a> {
    pub inner: &'a SimFileSystem,
    pub rival: Vec<u8>,
}

impl FileSystem for RacingFiles<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write_new(path, contents)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner
            .write(&path.with_file_name("latest"), &self.rival)?;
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
        self.inner.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

/// An object store on which a rival publication moves the pointer just before this one's
/// conditional put of it.
pub struct RacingObjects<'a> {
    pub inner: &'a dyn ObjectStore,
    pub rival: Vec<u8>,
}

impl ObjectStore for RacingObjects<'_> {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.inner.get(key)
    }
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.inner.put(key, bytes)
    }
    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        if key.ends_with("/latest") {
            self.inner.put(key, &self.rival)?;
        }
        self.inner.put_if(key, bytes, expected)
    }
    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.inner.delete(key)
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        self.inner.list(prefix)
    }
}
