//! The parts of [`super::SimFileSystem`]: its state, its locks and its streams.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mergus_ports::{Operation, Place, PortError, PortName};

use super::FileSystemFaults;
use super::disk::{Disk, Id, Name};
use crate::rng::{SimRng, lock};

#[derive(Debug)]
pub(super) struct State {
    pub(super) disk: Disk,
    pub(super) rng: SimRng,
    pub(super) faults: FileSystemFaults,
    pub(super) crash: Option<RenameCrash>,
}

impl State {
    /// Writes `contents` at `path`, a new file unless one is there, and returns its number.
    pub(super) fn store(&mut self, path: &Path, contents: &[u8]) -> Result<Id, PortError> {
        let state = self;
        let (directory, name) = state
            .disk
            .parent(path)
            .ok_or_else(|| missing(Operation::Write, path))?;
        let found = state.disk.find(path);
        if matches!(found, Some(Name::Directory(_))) {
            return Err(is_a_directory(Operation::Write, path));
        }
        state.full(path)?;
        if let Some(Name::File(id)) = found {
            state.disk.write(id, contents);
            return Ok(id);
        }
        let id = state.disk.new_file(contents);
        state.disk.insert(directory, name, Name::File(id));
        Ok(id)
    }

    /// Draws whether a write of `path` finds the disk full.
    pub(super) fn full(&mut self, path: &Path) -> Result<(), PortError> {
        self.space()
            .map_err(|error| place(Operation::Write, path).io(&error))
    }

    /// Draws whether a write finds the disk full.
    fn space(&mut self) -> io::Result<()> {
        if self.rng.hits(self.faults.full_disk) {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "simulated full disk: no space left on device",
            ));
        }
        Ok(())
    }
}

/// A lock of [`SimFileSystem`]: the path stays locked until it is dropped.
pub(super) struct HeldLock {
    pub(super) locks: Arc<Mutex<BTreeSet<PathBuf>>>,
    pub(super) path: PathBuf,
}

impl Drop for HeldLock {
    fn drop(&mut self) {
        lock(&self.locks).remove(&self.path);
    }
}

/// Where the next [`FileSystem::rename`] of a [`SimFileSystem`] crashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RenameCrash {
    /// The rename fails and nothing moves, as if the process died just before it.
    Before,
    /// The entry moves, then the rename fails, as if the process died just after it.
    After,
}

/// A stream of [`SimFileSystem::create`]: it keeps the bytes written and stores them as the
/// file on each flush and when dropped, wherever the file was moved meanwhile.
pub(super) struct SimWriter {
    pub(super) state: Arc<Mutex<State>>,
    pub(super) file: Id,
    pub(super) contents: Vec<u8>,
}

impl SimWriter {
    fn store(&self) {
        lock(&self.state).disk.write(self.file, &self.contents);
    }
}

impl Write for SimWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        lock(&self.state).space()?;
        self.contents.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.store();
        Ok(())
    }
}

impl Drop for SimWriter {
    fn drop(&mut self) {
        self.store();
    }
}

/// Returns the path as text for an error message.
pub(super) fn shown(path: &Path) -> String {
    path.display().to_string()
}

/// The place of `operation` on `path`.
pub(super) fn place(operation: Operation, path: &Path) -> Place {
    Place::new(PortName::FileSystem, operation, shown(path))
}

/// The failure of `operation` on `path`, where nothing exists.
pub(super) fn missing(operation: Operation, path: &Path) -> PortError {
    PortError::NotFound(place(operation, path))
}

/// The failure of `operation`, which works on a file, on the directory `path`.
pub(super) fn is_a_directory(operation: Operation, path: &Path) -> PortError {
    place(operation, path).failed("it is a directory")
}

pub(super) fn crashed(from: &Path) -> PortError {
    place(Operation::Rename, from).failed("simulated crash while it is renamed")
}

/// Syncs the directory that holds `path`, if it exists.
pub(super) fn sync_parent(disk: &mut Disk, path: &Path) {
    if let Some((directory, _)) = disk.parent(path) {
        disk.sync_directory(directory);
    }
}
