//! A program that ends after some changes to its files, for the tests that stop one at each step.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{Entry, FileLock, FileSystem, Message, PortError, SeekRead};

/// The files of this computer for a program that ends after some changes: it changes nothing more.
pub struct Ending {
    left: AtomicUsize,
}

impl Ending {
    pub fn after(steps: usize) -> Self {
        Self {
            left: AtomicUsize::new(steps),
        }
    }

    /// Whether the program is still there for one change more.
    fn step(&self) -> Result<(), PortError> {
        self.left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .map(|_| ())
            .map_err(|_| PortError::Failed(Message::said("the program ended")))
    }
}

impl FileSystem for Ending {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        RealFileSystem.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        RealFileSystem.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn std::io::Write + Send>, PortError> {
        self.step().and_then(|()| RealFileSystem.create(path))
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.write(path, contents))
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        RealFileSystem.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.step().and_then(|()| RealFileSystem.remove_file(path))
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.remove_dir_all(path))
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.step().and_then(|()| RealFileSystem.rename(from, to))
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.rename_dir(from, to))
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.create_dir_all(path))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        RealFileSystem.entry(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }
}
