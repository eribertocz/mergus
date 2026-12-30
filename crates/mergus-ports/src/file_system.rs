//! The `FileSystem` port: local files and directories.

use std::io::{Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};

use crate::{Disk, Operation, Place, PortError, PortName, Timestamp, message};

/// A file opened for streaming reads: [`Read`] and [`Seek`], sendable to another thread.
pub trait SeekRead: Read + Seek + Send {}

impl<T: Read + Seek + Send> SeekRead for T {}

/// An exclusive lock on a file, held until it is dropped, or until the process ends.
pub struct FileLock {
    /// What holds the lock: the open file, for the real file system.
    _held: Box<dyn Send>,
}

impl FileLock {
    /// A lock held as long as `held` lives.
    #[must_use]
    pub fn new(held: Box<dyn Send>) -> Self {
        Self { _held: held }
    }
}

impl std::fmt::Debug for FileLock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("FileLock")
    }
}

/// What an entry of a directory is, its symbolic link not followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link, whatever it points to.
    SymbolicLink,
    /// Anything else, such as a socket or a device.
    Other,
}

/// What [`FileSystem::entry`] knows of one entry: its kind, its size and its modification
/// time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    /// The kind of the entry.
    pub kind: EntryKind,
    /// The size in bytes: that of the file, of the link itself, or what the system reports
    /// for a directory.
    pub size: u64,
    /// The last modification of the entry itself.
    pub modified: Timestamp,
}

/// Local files and directories, and for each entry its kind, size and modification time.
pub trait FileSystem: Send + Sync {
    /// Returns the contents of the file at `path`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the file does not exist, and with
    /// a [`PortError`] of its kind when it cannot be read.
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError>;

    /// Opens the file at `path` for reading as a stream, so that it can be read piece by piece
    /// without holding it whole in memory.
    ///
    /// The default reads the whole file with [`FileSystem::read`]; the real and simulated
    /// file systems stream it.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the file does not exist, and with
    /// a [`PortError`] of its kind when it cannot be opened.
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        Ok(Box::new(Cursor::new(self.read(path)?)))
    }

    /// Creates or replaces the file at `path` and returns a stream that writes it piece by
    /// piece. Its parent must exist. The caller flushes the stream once it has written
    /// everything; an error of the last write may be lost when it is only dropped.
    ///
    /// The default fails: a file system that does not implement it cannot write streams.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the parent directory does not exist, and with
    /// a [`PortError`] of its kind when the file cannot be created.
    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        Err(PortError::Failed(message!(
            "ports-no-create-stream",
            path = path.display()
        )))
    }

    /// Flushes the contents of the existing file at `path` to the disk, so they survive a
    /// power loss or a crash of the system. Bytes written through a stream of
    /// [`FileSystem::create`] are flushed once the stream itself has been flushed.
    ///
    /// It flushes the directory of `path` too, so a new file's entry is on the disk. The
    /// default does nothing, for a file system with no disk; the simulator keeps the bytes
    /// volatile until this call (MG-REQ-0118).
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the file does not exist, and with
    /// a [`PortError`] of its kind when it cannot be flushed.
    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        let _ = path;
        Ok(())
    }

    /// Creates or replaces the file at `path` with `contents`. Its parent must exist. The
    /// bytes and a new entry reach the disk only with [`FileSystem::sync_file`].
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the parent directory does not exist, and with
    /// a [`PortError`] of its kind when the file cannot be written.
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError>;

    /// Keeps the first `length` bytes of the file at `path`, adds `contents` after them, and
    /// flushes the file to the disk: only `contents` is written, whatever the size of the
    /// file. With `length` 0 the file is created when it does not exist. Its parent must
    /// exist. A crash can leave a part of `contents`.
    ///
    /// The default reads the whole file and writes it again, as the simulated file system does
    /// in one step; the real one writes only `contents`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the parent directory does not exist, or when
    /// the file does not and `length` is not 0, and with a [`PortError`] of its kind when the
    /// file is shorter than `length` or cannot be written.
    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        let mut whole = match self.read(path) {
            Err(PortError::NotFound(_)) if length == 0 => Vec::new(),
            read => read?,
        };
        let kept = usize::try_from(length).unwrap_or(usize::MAX);
        if whole.len() < kept {
            let place = Place::new(
                PortName::FileSystem,
                Operation::Append,
                path.display().to_string(),
            );
            return Err(place.failed(message!("ports-why-shorter")));
        }
        whole.truncate(kept);
        whole.extend_from_slice(contents);
        self.write(path, &whole)?;
        self.sync_file(path)
    }

    /// Creates the file at `path` with `contents` only when nothing exists at `path`, in one
    /// step: a reader sees no file or every byte of it, and of two writers of the same path
    /// exactly one succeeds. Its parent must exist.
    ///
    /// The default fails: a file system that does not implement it cannot create files
    /// conditionally.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Conflict`] when something exists at `path`, which is left as
    /// it is, with [`PortError::NotFound`] when the parent directory does not exist, and with
    /// a [`PortError`] of its kind when the file cannot be written.
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let _ = contents;
        Err(PortError::Failed(message!(
            "ports-no-create-conditionally",
            path = path.display()
        )))
    }

    /// Creates, as [`FileSystem::write_new`] does, the program at `path` that every user can run.
    /// The default writes a plain file, for a file system whose programs never run.
    ///
    /// # Errors
    ///
    /// Fails as [`FileSystem::write_new`] does.
    fn write_new_program(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.write_new(path, contents)
    }

    /// Takes the exclusive lock of the file at `path`, creating the file if it does not
    /// exist, without waiting. Returns `None` when another holder has it. The lock is released
    /// when the returned [`FileLock`] is dropped, and by the operating system when the process
    /// ends, even after a crash. The file is left in place.
    ///
    /// The default grants every lock: it is not exclusive, and is meant only for a file system
    /// that no other caller uses at the same time, such as the simulator. The real file system
    /// takes an operating-system lock.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the parent directory does not exist, and with
    /// a [`PortError`] of its kind when the file cannot be opened or locked.
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        let _ = path;
        Ok(Some(FileLock::new(Box::new(()))))
    }

    /// Takes the exclusive lock of the existing file at `path`, as [`FileSystem::lock`] does,
    /// but never creates it: a caller can test a lock without leaving a file behind.
    ///
    /// The default checks that the file exists, then takes it with [`FileSystem::lock`]; the
    /// real file system opens the file without creating it.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when no file exists at `path`, and with
    /// a [`PortError`] of its kind when it cannot be opened or locked.
    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        if !self.exists(path)? {
            let place = Place::new(
                PortName::FileSystem,
                Operation::Lock,
                path.display().to_string(),
            );
            return Err(PortError::NotFound(place));
        }
        self.lock(path)
    }

    /// Removes the file at `path`. The removal reaches the disk when its directory is flushed.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the file does not exist, and with
    /// a [`PortError`] of its kind when it cannot be removed.
    fn remove_file(&self, path: &Path) -> Result<(), PortError>;

    /// Removes the directory at `path` with everything in it.
    ///
    /// The default fails: a file system that does not implement it cannot remove directories.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the directory does not exist, and with
    /// a [`PortError`] of its kind when it cannot be removed.
    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        Err(PortError::Failed(message!(
            "ports-no-remove-directory",
            path = path.display()
        )))
    }

    /// Moves the file at `from` to `to` in one step, replacing the file at `to` if there is
    /// one, so a reader sees either the old entry or the new one, never a part of it. Both
    /// paths must be on the same file system. The file is flushed first, then the directory
    /// of `to`, so after a crash `to` holds the old entry or every byte of the new one.
    ///
    /// The default fails: a file system that does not implement it cannot rename files.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when `from` or the parent of `to` does not exist,
    /// and with a [`PortError`] of its kind when the file cannot be moved.
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        Err(PortError::Failed(message!(
            "ports-no-rename",
            from = from.display(),
            to = to.display()
        )))
    }

    /// Moves the directory at `from`, with everything in it, to `to` in one step, so a reader
    /// sees it whole at `from` or whole at `to`, never a part of it at `to`. Nothing may
    /// exist at `to`, and its parent must exist. Both paths must be on the same file system.
    ///
    /// The default fails: a file system that does not implement it cannot rename directories.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Conflict`] when something exists at `to`, which is left as it
    /// is, with [`PortError::NotFound`] when `from` or the parent of `to` does not exist, and
    /// with a [`PortError`] of its kind when the directory cannot be moved.
    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        Err(PortError::Failed(message!(
            "ports-no-rename-directory",
            from = from.display(),
            to = to.display()
        )))
    }

    /// Creates the directory at `path` and every missing parent, and flushes the parent of
    /// each it creates, so that the new directories survive a crash.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when a directory cannot be created.
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError>;

    /// Creates the directory at `path`, and every missing parent, readable and writable only
    /// by the running user: mode `0700` on Unix (MG-REQ-1053.2). An existing directory gets
    /// that mode. The default creates it as [`FileSystem::create_dir_all`] does.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the directory cannot be created or limited.
    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        self.create_dir_all(path)
    }

    /// Returns the paths of the entries of the directory at `path`, sorted by component.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the directory does not exist, and with
    /// a [`PortError`] of its kind when it cannot be read.
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError>;

    /// Returns whether a file or directory exists at `path`.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the answer cannot be known.
    fn exists(&self, path: &Path) -> Result<bool, PortError>;

    /// Returns the absolute form of the existing `path`, with every symbolic link resolved
    /// and no `.` or `..` part, as the operating system reaches it.
    ///
    /// The default returns `path` as it is: it is meant for a file system without symbolic
    /// links. The real file system asks the operating system.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when nothing exists at `path`, and with
    /// a [`PortError`] of its kind when it cannot be resolved.
    fn canonicalize(&self, path: &Path) -> Result<PathBuf, PortError> {
        Ok(path.to_path_buf())
    }

    /// The disk that holds `path`, or that would hold it when nothing exists there.
    ///
    /// The default knows nothing of it: a folder of this computer, whose encryption cannot be
    /// told. The real file system asks the operating system.
    fn disk(&self, path: &Path) -> Disk {
        let _ = path;
        Disk::default()
    }

    /// Returns the kind, size and modification time of the entry at `path`, without following
    /// a symbolic link at `path`.
    ///
    /// The default fails: only the real and simulated file systems know their entries.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when nothing exists at `path`, and with
    /// a [`PortError`] of its kind when the entry cannot be read.
    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        Err(PortError::Failed(message!(
            "ports-no-describe",
            path = path.display()
        )))
    }
}
