//! The work folder of a test, where the loads keep what they read, and the process that dies
//! while it writes there or to the store.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mergus_load::PartFiles;
use mergus_ports::{
    Disk, Entry, FileSystem, Message, Operation, Place, PortError, PortName, SeekRead,
};
use mergus_sim::SimFileSystem;

/// The folder of the parts of the environment of a test.
const PARTS: &str = "/work/loads/prod";

/// Where the process of a load dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dies {
    /// Once it kept this many parts, or made this many commits after them.
    AfterParts(usize),
    /// After this many writes to the work folder and commits of the store.
    AfterWrites(usize),
}

/// The work folder, which outlives the processes that write in it.
#[derive(Default)]
pub struct Work {
    pub files: SimFileSystem,
    dies: Option<Dies>,
    left: Arc<AtomicUsize>,
    is_dead: AtomicBool,
    writes: AtomicUsize,
    kept: AtomicUsize,
    /// Whether the disk has no more room for a part.
    pub is_full: bool,
}

impl Work {
    /// Where a load keeps its parts.
    pub fn parts(&self) -> PartFiles<'_> {
        PartFiles {
            files: self,
            folder: Path::new(PARTS),
        }
    }

    /// Starts a process that dies as `dies` says; returns the writes it has left, which the store
    /// takes its commits from.
    pub fn start(&mut self, dies: Option<Dies>) -> Option<Arc<AtomicUsize>> {
        self.dies = dies;
        self.is_dead.store(false, Ordering::SeqCst);
        self.writes.store(0, Ordering::SeqCst);
        self.kept.store(0, Ordering::SeqCst);
        let (Dies::AfterParts(left) | Dies::AfterWrites(left)) = dies?;
        self.left.store(left, Ordering::SeqCst);
        Some(Arc::clone(&self.left))
    }

    /// The writes the last process made to the folder.
    pub fn writes(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }

    /// The parts the last process kept.
    pub fn kept(&self) -> usize {
        self.kept.load(Ordering::SeqCst)
    }

    /// Whether the folder keeps a load.
    pub fn holds_a_load(&self) -> bool {
        let folders = self.files.list_dir(Path::new(PARTS)).unwrap_or_default();
        !folders.is_empty()
    }

    /// Writes over the rows that the unfinished load keeps, so that they cannot be read.
    pub fn spoil(&self) {
        for folder in self.files.list_dir(Path::new(PARTS)).unwrap() {
            let rows = folder.join("rows.arrow");
            self.files.write(&rows, b"spoiled").unwrap();
        }
    }

    /// Takes one write of the process; `is_part` when it keeps a part.
    fn step(&self, is_part: bool) -> Result<(), PortError> {
        let dead = || PortError::Failed(Message::said("the process is dead"));
        if self.is_dead.load(Ordering::SeqCst) {
            return Err(dead());
        }
        let counts = match self.dies {
            None => false,
            Some(Dies::AfterParts(_)) => is_part,
            Some(Dies::AfterWrites(_)) => true,
        };
        if counts {
            if self.left.load(Ordering::SeqCst) == 0 {
                self.is_dead.store(true, Ordering::SeqCst);
                return Err(dead());
            }
            self.left.fetch_sub(1, Ordering::SeqCst);
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.kept.fetch_add(usize::from(is_part), Ordering::SeqCst);
        Ok(())
    }
}

impl FileSystem for Work {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.files.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.files.open(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.step(false)?;
        self.files.write(path, contents)
    }

    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        self.step(true)?;
        if self.is_full {
            let full = Place::new(PortName::FileSystem, Operation::Write, "rows");
            return Err(PortError::StorageFull(full.unexplained()));
        }
        self.files.append(path, length, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.step(false)?;
        self.files.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.step(false)?;
        self.files.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.step(false)?;
        self.files.rename(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.step(false)?;
        self.files.create_dir_all(path)
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        self.step(false)?;
        self.files.create_private_dir(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.files.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.files.exists(path)
    }

    fn disk(&self, path: &Path) -> Disk {
        self.files.disk(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.files.entry(path)
    }
}
