// size: one file system: every operation of the port, and the tests of what it writes at once
//! The local file system.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

mod directory;
mod disk;
mod entry;
mod failure;
mod lock;
mod private;

use crate::file_system::SeekRead;
use crate::{Disk, Entry, FileLock, FileSystem, Operation, PortError, message};
use directory::sync_directory;
use failure::{at, place, settled, shown};

/// The number of temporary files [`FileSystem::write_new`] has named in this process, so
/// that two writers never share one.
static TEMPORARIES: AtomicU64 = AtomicU64::new(0);

/// The operating system's file system.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealFileSystem;

impl FileSystem for RealFileSystem {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        settled(|| fs::read(path)).map_err(at(Operation::Read, path))
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let file = File::open(path).map_err(at(Operation::Open, path))?;
        Ok(Box::new(BufReader::new(file)))
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let file = File::create(path).map_err(at(Operation::Create, path))?;
        Ok(Box::new(BufWriter::new(file)))
    }

    /// Opens the file for writing, without writing or truncating it, because Windows
    /// flushes only a file opened so, and flushes it to the disk; on Unix it then flushes
    /// its directory, so a new file's entry is on the disk too.
    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|file| file.sync_all())
            .map_err(at(Operation::Flush, path))?;
        sync_directory(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        fs::write(path, contents).map_err(at(Operation::Write, path))
    }

    /// Cuts the file at `length`, writes `contents` there and flushes the file to the disk;
    /// on Unix it then flushes its directory when the file may be new.
    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        let failed = at(Operation::Append, path);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(may_be_new(length))
            .truncate(false)
            .open(path)
            .map_err(&failed)?;
        if file.metadata().map_err(&failed)?.len() < length {
            return Err(place(Operation::Append, path).failed(message!("ports-why-shorter")));
        }
        file.set_len(length)
            .and_then(|()| file.seek(SeekFrom::Start(length)))
            .and_then(|_| file.write_all(contents))
            .and_then(|()| file.sync_all())
            .map_err(&failed)?;
        if may_be_new(length) {
            sync_directory(path)?;
        }
        Ok(())
    }

    /// Writes a temporary file of its own next to `path` and flushes it to the disk, then
    /// hard-links it to `path`, which the operating system refuses when `path` exists, and
    /// removes the temporary name. On a file system without hard links (FAT, exFAT, some
    /// network or FUSE mounts) it renames the temporary file onto `path` instead, under an
    /// operating-system lock on `.<name>.lock` beside it, after checking that `path` does
    /// not exist; that check holds only against writers that take the same lock. On Unix it
    /// then flushes the directory of `path`.
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        create_new(path, contents, |_| Ok(()))
    }

    fn write_new_program(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        create_new(path, contents, executable)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        lock::try_lock(path, true)
    }

    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        lock::try_lock(path, false)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        fs::remove_file(path).map_err(at(Operation::Remove, path))
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        fs::remove_dir_all(path).map_err(at(Operation::Remove, path))
    }

    /// Flushes the file at `from` to the disk first, so that after a power loss `to` holds
    /// either the old entry or every byte of the new one; on Unix it then flushes the
    /// directory of `to`, so the rename itself is on the disk.
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let failed = at(Operation::Rename, from);
        // Windows flushes only a file opened for writing; nothing is written or truncated.
        let source = settled(|| fs::OpenOptions::new().read(true).write(true).open(from));
        source.and_then(|file| file.sync_all()).map_err(&failed)?;
        settled(|| fs::rename(from, to)).map_err(failed)?;
        sync_directory(to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        directory::rename(from, to)
    }

    /// Creates the missing directories, then on Unix flushes the parent of each it created,
    /// so that they are on the disk (MG-REQ-0118).
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let missing: Vec<&Path> = path.ancestors().take_while(|dir| !dir.exists()).collect();
        fs::create_dir_all(path).map_err(at(Operation::Create, path))?;
        missing.iter().rev().try_for_each(|dir| sync_directory(dir))
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        private::create(path).map_err(at(Operation::Create, path))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        let error = at(Operation::List, path);
        let mut entries = Vec::new();
        for entry in fs::read_dir(path).map_err(&error)? {
            entries.push(entry.map_err(&error)?.path());
        }
        // They differ only in their last component: comparing them whole, as text, is the same
        // order and much less work.
        entries.sort_by(|one, other| one.as_os_str().cmp(other.as_os_str()));
        Ok(entries)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        path.try_exists().map_err(at(Operation::Describe, path))
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, PortError> {
        fs::canonicalize(path).map_err(at(Operation::Resolve, path))
    }

    fn disk(&self, path: &Path) -> Disk {
        disk::of(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        entry::of(path).map_err(at(Operation::Describe, path))
    }
}

/// Whether a file of which an append keeps `length` bytes may be a new one: the append then
/// creates it when it is missing, and flushes its directory, or a power cut could lose it.
fn may_be_new(length: u64) -> bool {
    length == 0
}

/// A temporary path next to `path` that no other call of this process uses:
/// `.<name>.<process>.<count>.new`.
fn temporary(path: &Path) -> Result<PathBuf, PortError> {
    let name = path
        .file_name()
        .ok_or_else(|| place(Operation::Write, path).failed(message!("ports-why-no-file-name")))?;
    let count = TEMPORARIES.fetch_add(1, Ordering::Relaxed);
    let process = std::process::id();
    Ok(path.with_file_name(format!(".{}.{process}.{count}.new", name.to_string_lossy())))
}

/// Gives `path` the contents of `temporary` when nothing exists at `path`: a hard link, or,
/// on a file system without hard links, [`rename_new`].
fn link_new(temporary: &Path, path: &Path) -> Result<(), PortError> {
    match fs::hard_link(temporary, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(PortError::Conflict(shown(path)))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Err(at(Operation::Write, path)(error))
        }
        Err(_) => rename_new(temporary, path),
    }
}

/// Renames `temporary` onto `path` when nothing exists at `path`, holding an
/// operating-system lock on `.<name>.lock` beside `path` while it checks and renames. The
/// operating system releases the lock when the process ends.
fn rename_new(temporary: &Path, path: &Path) -> Result<(), PortError> {
    let name = path
        .file_name()
        .ok_or_else(|| place(Operation::Write, path).failed(message!("ports-why-no-file-name")))?;
    let lock = path.with_file_name(format!(".{}.lock", name.to_string_lossy()));
    let failed = at(Operation::Write, path);
    let held = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock)
        .map_err(&failed)?;
    held.lock().map_err(&failed)?;
    if path.try_exists().map_err(&failed)? {
        return Err(PortError::Conflict(shown(path)));
    }
    settled(|| fs::rename(temporary, path)).map_err(failed)
}

/// Creates `path` with `contents`, whole and only once: see [`RealFileSystem::write_new`]. `ready`
/// changes the temporary file before it takes its name.
fn create_new(
    path: &Path,
    contents: &[u8],
    ready: fn(&Path) -> io::Result<()>,
) -> Result<(), PortError> {
    let temporary = temporary(path)?;
    let created = write_synced(&temporary, contents)
        .and_then(|()| ready(&temporary))
        .map_err(at(Operation::Write, path))
        .and_then(|()| link_new(&temporary, path));
    // Whatever happened, the temporary name goes: a failure to remove it leaves a hidden
    // file next to `path`, never a part of `path`, and the next write of the same
    // temporary name overwrites it.
    let _ = fs::remove_file(&temporary);
    created?;
    // The file exists from here on, so a failed flush of its directory is not reported:
    // a retry would find the file and fail with a conflict.
    let _ = sync_directory(path);
    Ok(())
}

/// Lets the file at `path` be run.
#[cfg(unix)]
pub(super) fn executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// A file ending in `.exe` can be run.
#[cfg(not(unix))]
pub(super) fn executable(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Creates or truncates the file `path`, writes `contents` and flushes it to the disk.
fn write_synced(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{RealFileSystem, may_be_new};
    use crate::{FileSystem, PortError};

    fn scratch(name: &str) -> PathBuf {
        crate::real::scratch::new_in(std::env::temp_dir(), &format!("mergus-{name}"))
    }

    #[test]
    fn real_file_system_writes_reads_lists_and_removes() {
        let dir = scratch("file-system");
        let fs = RealFileSystem;
        fs.write(&dir.join("b.txt"), b"two").unwrap();
        fs.write(&dir.join("a.txt"), b"one").unwrap();
        assert_eq!(fs.read(&dir.join("a.txt")).unwrap(), b"one");
        assert_eq!(
            fs.list_dir(&dir).unwrap(),
            [dir.join("a.txt"), dir.join("b.txt")]
        );
        fs.remove_file(&dir.join("a.txt")).unwrap();
        assert!(!fs.exists(&dir.join("a.txt")).unwrap());
        fs.create_dir_all(&dir.join("tree").join("leaf")).unwrap();
        fs.write(&dir.join("tree").join("leaf").join("c.txt"), b"three")
            .unwrap();
        fs.remove_dir_all(&dir.join("tree")).unwrap();
        assert!(!fs.exists(&dir.join("tree")).unwrap());
        assert!(matches!(
            fs.remove_dir_all(&dir.join("tree")),
            Err(PortError::NotFound(_))
        ));
        assert!(matches!(
            fs.read(&dir.join("a.txt")),
            Err(PortError::NotFound(_))
        ));
    }

    /// MG-REQ-1355: an append flushes the directory of a file it may have created, and of no
    /// other.
    #[test]
    fn mg_req_1355_only_an_append_that_keeps_nothing_may_make_a_file() {
        assert!(may_be_new(0));
        assert!(!may_be_new(1));
        assert!(!may_be_new(u64::MAX));
    }

    #[test]
    fn real_file_system_streams_files() {
        use std::io::{Read, Seek, SeekFrom, Write};

        let dir = scratch("streams");
        let fs = RealFileSystem;
        let path = dir.join("stream.bin");
        let mut writer = fs.create(&path).unwrap();
        writer.write_all(b"one ").unwrap();
        writer.write_all(b"two").unwrap();
        writer.flush().unwrap();
        drop(writer);
        let mut reader = fs.open(&path).unwrap();
        reader.seek(SeekFrom::Start(4)).unwrap();
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "two");
        assert!(matches!(
            fs.open(&dir.join("missing")),
            Err(PortError::NotFound(_))
        ));
        assert!(matches!(
            fs.create(&dir.join("no").join("parent")),
            Err(PortError::NotFound(_))
        ));
    }

    #[test]
    fn real_file_system_renames_in_one_step() {
        let dir = scratch("rename");
        let fs = RealFileSystem;
        fs.write(&dir.join("complete.json.tmp"), b"new").unwrap();
        fs.write(&dir.join("complete.json"), b"old").unwrap();
        fs.rename(&dir.join("complete.json.tmp"), &dir.join("complete.json"))
            .unwrap();
        assert_eq!(fs.read(&dir.join("complete.json")).unwrap(), b"new");
        assert!(!fs.exists(&dir.join("complete.json.tmp")).unwrap());
        assert!(matches!(
            fs.rename(&dir.join("missing"), &dir.join("other")),
            Err(PortError::NotFound(_))
        ));
    }

    #[test]
    fn real_file_system_creates_a_new_file_only_once() {
        let dir = scratch("write-new");
        let fs = RealFileSystem;
        let path = dir.join("document.json");
        fs.write_new(&path, b"first").unwrap();
        assert!(matches!(
            fs.write_new(&path, b"second"),
            Err(PortError::Conflict(_))
        ));
        assert_eq!(fs.read(&path).unwrap(), b"first");
        assert_eq!(
            fs.list_dir(&dir).unwrap(),
            [path],
            "no temporary file is left"
        );
        assert!(matches!(
            fs.write_new(&dir.join("no").join("parent"), b"x"),
            Err(PortError::NotFound(_))
        ));
    }

    #[test]
    fn real_file_system_renames_a_new_file_without_hard_links() {
        let dir = scratch("rename-new");
        let fs = RealFileSystem;
        let path = dir.join("document.json");
        // A temporary file that is gone fails before the lock, whose file is not left.
        let gone = super::link_new(&dir.join("gone.tmp"), &path);
        assert!(matches!(gone, Err(PortError::NotFound(_))));
        assert!(fs.list_dir(&dir).unwrap().is_empty());
        // No system links a directory: it is renamed.
        fs.create_dir_all(&dir.join("linked")).unwrap();
        super::link_new(&dir.join("linked"), &dir.join("moved")).unwrap();
        assert!(dir.join("moved").is_dir());
        fs.write(&dir.join("first.tmp"), b"first").unwrap();
        super::rename_new(&dir.join("first.tmp"), &path).unwrap();
        fs.write(&dir.join("second.tmp"), b"second").unwrap();
        assert!(matches!(
            super::rename_new(&dir.join("second.tmp"), &path),
            Err(PortError::Conflict(_))
        ));
        assert_eq!(fs.read(&path).unwrap(), b"first");
    }

    #[test]
    fn real_file_system_overwrites_a_leftover_temporary_file() {
        let dir = scratch("leftover");
        // A crash left a temporary file under the name the next call uses.
        let leftover = dir.join(".document.json.1.0.new");
        RealFileSystem
            .write(&leftover, b"a longer leftover")
            .unwrap();
        super::write_synced(&leftover, b"new").unwrap();
        assert_eq!(RealFileSystem.read(&leftover).unwrap(), b"new");
    }

    #[test]
    fn real_file_system_creates_a_new_file_once_across_threads() {
        let dir = scratch("write-new-race");
        let path = dir.join("document.json");
        let barrier = std::sync::Barrier::new(8);
        let results: Vec<Result<(), PortError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8_u8)
                .map(|writer| {
                    let (path, barrier) = (&path, &barrier);
                    scope.spawn(move || {
                        barrier.wait();
                        RealFileSystem.write_new(path, &[writer])
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let winners: Vec<u8> = (0..8_u8)
            .filter(|w| results[usize::from(*w)].is_ok())
            .collect();
        assert_eq!(winners.len(), 1, "{results:?}");
        assert!(
            results
                .iter()
                .all(|result| result.is_ok() || matches!(result, Err(PortError::Conflict(_))))
        );
        assert_eq!(RealFileSystem.read(&path).unwrap(), winners);
    }

    #[test]
    fn real_file_system_locks_a_file_exclusively() {
        let dir = scratch("lock");
        let fs = RealFileSystem;
        let path = dir.join("key.lock");
        let held = fs.lock(&path).unwrap();
        assert!(held.is_some());
        assert!(fs.lock(&path).unwrap().is_none());
        drop(held);
        assert!(fs.lock(&path).unwrap().is_some());
        assert!(fs.exists(&path).unwrap());
        assert!(matches!(
            fs.lock(&dir.join("no").join("parent")),
            Err(PortError::NotFound(_))
        ));
    }
}
