//! A file system that logs the catalog files it writes to the shared log of a publication.

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use mergus_ports::{FileLock, FileSystem, Message, PortError};
use mergus_sim::SimFileSystem;

use super::fixture::Log;

/// A file system that logs the files it creates or renames onto, as `file <path>` relative
/// to the catalog root, and fails a write whose path contains `fail`.
pub struct Files {
    pub inner: SimFileSystem,
    pub log: Log,
    pub fail: Mutex<Option<String>>,
    /// The lock file whose taking first deletes its record, as the run that wrote it does
    /// when it publishes.
    pub vanish: Mutex<Option<String>>,
}

impl Files {
    pub fn new(log: &Log) -> Self {
        Self {
            inner: SimFileSystem::new(),
            log: log.clone(),
            fail: Mutex::new(None),
            vanish: Mutex::new(None),
        }
    }

    pub fn fail_on(&self, part: &str) {
        *self.fail.lock().unwrap() = Some(part.to_owned());
    }

    /// Logs the write of `path` when it fails as asked or `write` succeeds: a write refused
    /// because the file exists is not logged.
    fn written(
        &self,
        path: &Path,
        write: impl FnOnce() -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        let shown = slashed(path);
        let entry = format!("file {}", shown.trim_start_matches("gold/catalog/"));
        if let Some(part) = self.fail.lock().unwrap().as_deref()
            && shown.contains(part)
        {
            self.log.push(entry);
            return Err(PortError::Failed(Message::said(format!(
                "`{shown}` failed"
            ))));
        }
        write()?;
        self.log.push(entry);
        Ok(())
    }
}

/// The components of `path` after its root, separated by `/` whatever the platform.
fn slashed(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

impl FileSystem for Files {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.written(path, || self.inner.write_new(path, contents))
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        if let Some(part) = self.vanish.lock().unwrap().as_deref()
            && slashed(path).ends_with(part)
        {
            self.inner
                .remove_file(&path.with_extension("json"))
                .unwrap();
        }
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.written(to, || self.inner.rename(from, to))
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
