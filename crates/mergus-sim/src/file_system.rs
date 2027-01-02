// size: one port: every operation of the simulated file system, on one state
//! A simulated file system held in memory, which models durability (MG-REQ-0118).

mod disk;
mod parts;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mergus_ports::{
    Entry, EntryKind, FileLock, FileSystem, Operation, PortError, SeekRead, Timestamp,
};

use crate::rng::{Rate, SimRng, lock};
use disk::{Disk, Name};
use parts::{
    HeldLock, RenameCrash, SimWriter, State, crashed, is_a_directory, missing, place, shown,
    sync_parent,
};

/// The file-system faults to inject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileSystemFaults {
    /// How often a write fails because the disk is full (MG-REQ-0118.3).
    pub full_disk: Rate,
}

/// Files and directories in memory. Paths are compared by component (MG-REQ-0189); a path
/// with no parent, such as `/` or a single name, always has an existing parent. A stream from
/// [`FileSystem::open`] reads the file as it was when opened; one from
/// [`FileSystem::create`] stores what it holds each time it is flushed, and when dropped.
/// A lock of [`FileSystem::lock`] is exclusive, as the operating system's: no other holder
/// gets it until it is dropped, which a process that dies does. Every entry was modified at
/// the Unix epoch unless [`SimFileSystem::set_modified`] says otherwise.
///
/// It models durability as the real file system of `mergus-ports` uses the disk
/// (MG-REQ-0118): bytes written stay volatile until the file is synced, and a new, renamed or
/// removed entry until its directory is. [`FileSystem::sync_file`] syncs the file and its
/// directory; [`FileSystem::write_new`] writes a synced file and syncs its directory;
/// [`FileSystem::rename`] syncs the file, then the directory of its target, and
/// [`FileSystem::rename_dir`] both directories; [`FileSystem::create_dir_all`] syncs the
/// parent of each directory it creates. [`FileSystem::write`], a stream of
/// [`FileSystem::create`], the removals and the file a lock creates are volatile.
/// [`SimFileSystem::crash`] drops what is volatile. Each write of bytes may fail with a full
/// disk, as [`FileSystemFaults`] says, and then writes nothing.
/// A clone is the same file system.
#[derive(Clone, Debug)]
pub struct SimFileSystem {
    state: Arc<Mutex<State>>,
    modified: Arc<Mutex<BTreeMap<PathBuf, Timestamp>>>,
    /// The disk of each folder that has one of its own.
    disks: Arc<Mutex<BTreeMap<PathBuf, mergus_ports::Disk>>>,
    locks: Arc<Mutex<BTreeSet<PathBuf>>>,
}

impl Default for SimFileSystem {
    fn default() -> Self {
        Self::with_faults(0, FileSystemFaults::default())
    }
}

impl SimFileSystem {
    /// Returns an empty file system that never fails.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns an empty file system with the faults of `faults`, drawn from `seed`.
    #[must_use]
    pub fn with_faults(seed: u64, faults: FileSystemFaults) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                disk: Disk::default(),
                rng: SimRng::new(seed),
                faults,
                crash: None,
            })),
            modified: Arc::default(),
            disks: Arc::default(),
            locks: Arc::default(),
        }
    }

    /// The process dies: afterwards the file system holds only what was on the disk. The last
    /// write to a file, if it was not synced, is lost or kept up to a prefix drawn from
    /// `seed`, a torn write (MG-REQ-0118.2). Locks stay with their holders, which drop them as
    /// a dead process does.
    pub fn crash(&self, seed: u64) {
        let mut state = lock(&self.state);
        state.crash = None;
        state.disk.crash(&mut SimRng::new(seed));
    }

    /// Creates a symbolic link at `link` to `target`, which need not exist. The parent of
    /// `link` must exist, and nothing at `link`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the parent of `link` does not exist, and with
    /// [`PortError::Conflict`] when something exists at `link`.
    pub fn symlink(&self, target: &Path, link: &Path) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        let (directory, name) = state
            .disk
            .parent(link)
            .ok_or_else(|| missing(Operation::Create, link))?;
        if state.disk.find(link).is_some() {
            return Err(PortError::Conflict(shown(link)));
        }
        state
            .disk
            .insert(directory, name, Name::Link(target.to_path_buf()));
        Ok(())
    }

    /// Sets the disk [`FileSystem::disk`] gives for `folder` and what it holds.
    pub fn set_disk(&self, folder: &Path, disk: mergus_ports::Disk) {
        lock(&self.disks).insert(folder.to_path_buf(), disk);
    }

    /// Sets the modification time [`FileSystem::entry`] gives for `path`.
    pub fn set_modified(&self, path: &Path, modified: Timestamp) {
        lock(&self.modified).insert(path.to_path_buf(), modified);
    }

    /// Makes the next [`FileSystem::rename`] fail with nothing moved, as if the process died
    /// just before it. It applies once.
    pub fn crash_before_next_rename(&self) {
        lock(&self.state).crash = Some(RenameCrash::Before);
    }

    /// Makes the next [`FileSystem::rename`] move its entry and then fail, as if the process
    /// died just after it. It applies once.
    pub fn crash_after_next_rename(&self) {
        lock(&self.state).crash = Some(RenameCrash::After);
    }

    /// Takes the crash of the next rename, failing when it falls before it.
    fn rename_crash(&self, from: &Path) -> Result<Option<RenameCrash>, PortError> {
        let crash = lock(&self.state).crash.take();
        if crash == Some(RenameCrash::Before) {
            return Err(crashed(from));
        }
        Ok(crash)
    }
}

impl FileSystem for SimFileSystem {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let state = lock(&self.state);
        match state.disk.find(path) {
            Some(Name::File(id)) => Ok(state.disk.read(id)),
            Some(Name::Link(target)) => {
                drop(state);
                self.read(&target)
            }
            Some(Name::Directory(_)) => Err(is_a_directory(Operation::Read, path)),
            None => Err(missing(Operation::Read, path)),
        }
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        Ok(Box::new(Cursor::new(self.read(path)?)))
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let file = lock(&self.state).store(path, &[])?;
        Ok(Box::new(SimWriter {
            state: Arc::clone(&self.state),
            file,
            contents: Vec::new(),
        }))
    }

    /// Syncs the file's bytes, those of its target when it is a link, then its directory.
    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        let mut target = path.to_path_buf();
        let id = loop {
            match state.disk.find(&target) {
                Some(Name::File(id)) => break id,
                Some(Name::Link(next)) => target = next,
                Some(Name::Directory(_)) => return Err(is_a_directory(Operation::Flush, path)),
                None => return Err(missing(Operation::Flush, path)),
            }
        };
        state.disk.sync_file(id);
        sync_parent(&mut state.disk, path);
        Ok(())
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        lock(&self.state).store(path, contents).map(|_| ())
    }

    /// Writes the kept bytes and `contents` in one step, then syncs the file and its directory.
    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        let mut whole = match self.read(path) {
            Err(PortError::NotFound(_)) if length == 0 => Vec::new(),
            read => read?,
        };
        let kept = usize::try_from(length).unwrap_or(usize::MAX);
        if whole.len() < kept {
            return Err(
                place(Operation::Append, path).failed("it is shorter than the part to keep")
            );
        }
        whole.truncate(kept);
        whole.extend_from_slice(contents);
        self.write(path, &whole)?;
        self.sync_file(path)
    }

    /// Creates the file `path` if it does not exist, then locks it unless another holder has
    /// it.
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        {
            let mut state = lock(&self.state);
            let (directory, name) = state
                .disk
                .parent(path)
                .ok_or_else(|| missing(Operation::Lock, path))?;
            match state.disk.find(path) {
                Some(Name::Directory(_)) => return Err(is_a_directory(Operation::Lock, path)),
                Some(Name::File(_) | Name::Link(_)) => {}
                None => {
                    let id = state.disk.new_file(&[]);
                    state.disk.insert(directory, name, Name::File(id));
                }
            }
        }
        if !lock(&self.locks).insert(path.to_path_buf()) {
            return Ok(None);
        }
        Ok(Some(FileLock::new(Box::new(HeldLock {
            locks: Arc::clone(&self.locks),
            path: path.to_path_buf(),
        }))))
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        let (directory, name) = state
            .disk
            .parent(path)
            .ok_or_else(|| missing(Operation::Write, path))?;
        if state.disk.find(path).is_some() {
            return Err(PortError::Conflict(shown(path)));
        }
        state.full(path)?;
        let id = state.disk.new_file(contents);
        state.disk.sync_file(id);
        state.disk.insert(directory, name, Name::File(id));
        state.disk.sync_directory(directory);
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        match (state.disk.find(path), state.disk.parent(path)) {
            (Some(Name::File(_) | Name::Link(_)), Some((directory, name))) => {
                state.disk.remove(directory, &name);
                Ok(())
            }
            (Some(Name::Directory(_)), _) => Err(is_a_directory(Operation::Remove, path)),
            _ => Err(missing(Operation::Remove, path)),
        }
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        match (state.disk.find(path), state.disk.parent(path)) {
            (Some(Name::Directory(_)), Some((directory, name))) => {
                state.disk.remove(directory, &name);
                Ok(())
            }
            (Some(Name::File(_) | Name::Link(_)), _) => {
                Err(place(Operation::Remove, path).failed("it is a file"))
            }
            _ => Err(missing(Operation::Remove, path)),
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let crash = self.rename_crash(from)?;
        let mut state = lock(&self.state);
        let moved = match (state.disk.find(from), state.disk.parent(from)) {
            (Some(Name::Directory(_)), _) => return Err(is_a_directory(Operation::Rename, from)),
            (Some(moved), Some(source)) => (moved, source),
            _ => return Err(missing(Operation::Rename, from)),
        };
        let (directory, name) = state
            .disk
            .parent(to)
            .ok_or_else(|| missing(Operation::Rename, to))?;
        if matches!(state.disk.find(to), Some(Name::Directory(_))) {
            return Err(is_a_directory(Operation::Rename, to));
        }
        let (entry, (source, source_name)) = moved;
        if let Name::File(id) = entry {
            state.disk.sync_file(id);
        }
        state.disk.remove(source, &source_name);
        state.disk.insert(directory, name, entry);
        state.disk.sync_directory(directory);
        if crash == Some(RenameCrash::After) {
            return Err(crashed(from));
        }
        Ok(())
    }

    /// Moves every entry under `from` at once, then syncs both directories;
    /// [`SimFileSystem::crash_before_next_rename`] and
    /// [`SimFileSystem::crash_after_next_rename`] apply to it as to a file.
    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let crash = self.rename_crash(from)?;
        let mut state = lock(&self.state);
        let (moved, source, source_name) = match (state.disk.find(from), state.disk.parent(from)) {
            (Some(moved @ Name::Directory(_)), Some((source, name))) => (moved, source, name),
            (Some(Name::File(_) | Name::Link(_)), _) => {
                return Err(place(Operation::Rename, from).failed("it is not a directory"));
            }
            _ => return Err(missing(Operation::Rename, from)),
        };
        let (directory, name) = state
            .disk
            .parent(to)
            .ok_or_else(|| missing(Operation::Rename, to))?;
        if state.disk.find(to).is_some() || to.starts_with(from) {
            return Err(PortError::Conflict(shown(to)));
        }
        state.disk.remove(source, &source_name);
        state.disk.insert(directory, name, moved);
        state.disk.sync_directory(directory);
        state.disk.sync_directory(source);
        if crash == Some(RenameCrash::After) {
            return Err(crashed(from));
        }
        Ok(())
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        let mut current = PathBuf::new();
        for component in path.components() {
            current.push(component);
            let Some((directory, name)) = state.disk.parent(&current) else {
                continue;
            };
            match state.disk.find(&current) {
                Some(Name::File(_) | Name::Link(_)) => {
                    return Err(place(Operation::Create, &current).failed("it is a file"));
                }
                Some(Name::Directory(_)) => {}
                None => {
                    let id = state.disk.new_directory();
                    state.disk.insert(directory, name, Name::Directory(id));
                    state.disk.sync_directory(directory);
                }
            }
        }
        Ok(())
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        let state = lock(&self.state);
        match state.disk.find(path) {
            Some(Name::Directory(id)) => Ok(state
                .disk
                .names(id)
                .into_iter()
                .map(|name| path.join(name))
                .collect()),
            _ => Err(missing(Operation::List, path)),
        }
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        Ok(path.parent().is_none() || lock(&self.state).disk.find(path).is_some())
    }

    /// A file's size is its length, a link's that of its target's path, and a directory's 0.
    fn disk(&self, path: &Path) -> mergus_ports::Disk {
        let disks = lock(&self.disks);
        let nearest = path.ancestors().find_map(|folder| disks.get(folder));
        nearest.cloned().unwrap_or_default()
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        let state = lock(&self.state);
        let (kind, size) = match state.disk.find(path) {
            Some(Name::File(id)) => (EntryKind::File, state.disk.read(id).len()),
            Some(Name::Link(target)) => (EntryKind::SymbolicLink, target.as_os_str().len()),
            Some(Name::Directory(_)) => (EntryKind::Directory, 0),
            None => return Err(missing(Operation::Describe, path)),
        };
        drop(state);
        let modified = lock(&self.modified)
            .get(path)
            .copied()
            .unwrap_or(Timestamp::from_unix_nanos(0));
        Ok(Entry {
            kind,
            size: u64::try_from(size).unwrap_or(u64::MAX),
            modified,
        })
    }
}
