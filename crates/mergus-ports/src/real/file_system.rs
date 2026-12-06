//! The local file system.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::port_error;
use crate::file_system::SeekRead;
use crate::{Entry, EntryKind, FileLock, FileSystem, PortError, Timestamp};

/// The number of temporary files [`FileSystem::write_new`] has named in this process, so
/// that two writers never share one.
static TEMPORARIES: AtomicU64 = AtomicU64::new(0);

/// The operating system's file system.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealFileSystem;

/// Returns the path as text for an error message.
fn shown(path: &Path) -> String {
    path.display().to_string()
}

impl FileSystem for RealFileSystem {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        fs::read(path).map_err(|error| port_error(&shown(path), &error))
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let file = File::open(path).map_err(|error| port_error(&shown(path), &error))?;
        Ok(Box::new(BufReader::new(file)))
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let file = File::create(path).map_err(|error| port_error(&shown(path), &error))?;
        Ok(Box::new(BufWriter::new(file)))
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        fs::write(path, contents).map_err(|error| port_error(&shown(path), &error))
    }

    /// Writes a temporary file of its own next to `path` and flushes it to the disk, then
    /// hard-links it to `path`, which the operating system refuses when `path` exists, and
    /// removes the temporary name. On a file system without hard links (FAT, exFAT, some
    /// network or FUSE mounts) it renames the temporary file onto `path` instead, under an
    /// operating-system lock on `.<name>.lock` beside it, after checking that `path` does
    /// not exist; that check holds only against writers that take the same lock. On Unix it
    /// then flushes the directory of `path`.
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        let temporary = temporary(path)?;
        let created = write_synced(&temporary, contents)
            .map_err(|error| port_error(&shown(path), &error))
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

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|error| port_error(&shown(path), &error))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(FileLock::new(Box::new(file)))),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(port_error(&shown(path), &error)),
        }
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        fs::remove_file(path).map_err(|error| port_error(&shown(path), &error))
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        fs::remove_dir_all(path).map_err(|error| port_error(&shown(path), &error))
    }

    /// Flushes the file at `from` to the disk first, so that after a power loss `to` holds
    /// either the old entry or every byte of the new one; on Unix it then flushes the
    /// directory of `to`, so the rename itself is on the disk.
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let failed = |error: std::io::Error| port_error(&shown(from), &error);
        // Windows flushes only a file opened for writing; nothing is written or truncated.
        let source = fs::OpenOptions::new().read(true).write(true).open(from);
        source.and_then(|file| file.sync_all()).map_err(failed)?;
        fs::rename(from, to).map_err(failed)?;
        #[cfg(unix)]
        if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(|error| port_error(&shown(parent), &error))?;
        }
        Ok(())
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        fs::create_dir_all(path).map_err(|error| port_error(&shown(path), &error))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        let error = |error: std::io::Error| port_error(&shown(path), &error);
        let mut entries = Vec::new();
        for entry in fs::read_dir(path).map_err(error)? {
            entries.push(entry.map_err(error)?.path());
        }
        entries.sort();
        Ok(entries)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        path.try_exists()
            .map_err(|error| port_error(&shown(path), &error))
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        let failed = |error: io::Error| port_error(&shown(path), &error);
        let metadata = fs::symlink_metadata(path).map_err(failed)?;
        let file_type = metadata.file_type();
        let kind = if file_type.is_symlink() {
            EntryKind::SymbolicLink
        } else if file_type.is_file() {
            EntryKind::File
        } else if file_type.is_dir() {
            EntryKind::Directory
        } else {
            EntryKind::Other
        };
        let modified = metadata.modified().map_err(failed)?;
        Ok(Entry {
            kind,
            size: metadata.len(),
            modified: unix_time(modified),
        })
    }
}

/// The [`Timestamp`] of a time of the operating system, before the Unix epoch included.
fn unix_time(time: std::time::SystemTime) -> Timestamp {
    let nanos = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => i128::try_from(after.as_nanos()).unwrap_or(i128::MAX),
        Err(before) => i128::try_from(before.duration().as_nanos()).map_or(i128::MIN, |n| -n),
    };
    Timestamp::from_unix_nanos(nanos)
}

/// A temporary path next to `path` that no other call of this process uses:
/// `.<name>.<process>.<count>.new`.
fn temporary(path: &Path) -> Result<PathBuf, PortError> {
    let name = path
        .file_name()
        .ok_or_else(|| PortError::Failed(format!("`{}` has no file name", shown(path))))?;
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
            Err(port_error(&shown(path), &error))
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
        .ok_or_else(|| PortError::Failed(format!("`{}` has no file name", shown(path))))?;
    let lock = path.with_file_name(format!(".{}.lock", name.to_string_lossy()));
    let failed = |error: io::Error| port_error(&shown(path), &error);
    let held = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock)
        .map_err(failed)?;
    held.lock().map_err(failed)?;
    if path.try_exists().map_err(failed)? {
        return Err(PortError::Conflict(shown(path)));
    }
    fs::rename(temporary, path).map_err(failed)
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

/// On Unix, flushes the directory of `path`, so that its new entry is on the disk.
fn sync_directory(path: &Path) -> Result<(), PortError> {
    #[cfg(unix)]
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| port_error(&shown(parent), &error))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::RealFileSystem;
    use crate::{FileSystem, PortError};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("mergus-ports-tests")
            .join(format!("{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        RealFileSystem.create_dir_all(&dir).unwrap();
        dir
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

    #[test]
    fn real_file_system_describes_entries_without_following_links() {
        use crate::EntryKind;

        let dir = scratch("entries");
        let fs = RealFileSystem;
        fs.write(&dir.join("data.csv"), b"a,b\n").unwrap();
        fs.create_dir_all(&dir.join("folder")).unwrap();
        let file = fs.entry(&dir.join("data.csv")).unwrap();
        assert_eq!((file.kind, file.size), (EntryKind::File, 4));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let age = i128::try_from(now).unwrap() - file.modified.unix_nanos();
        assert!((0..600_000_000_000).contains(&age), "{age}");
        assert_eq!(
            fs.entry(&dir.join("folder")).unwrap().kind,
            EntryKind::Directory
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("data.csv"), dir.join("link.csv")).unwrap();
            let link = fs.entry(&dir.join("link.csv")).unwrap();
            assert_eq!(link.kind, EntryKind::SymbolicLink);
        }
        assert!(matches!(
            fs.entry(&dir.join("missing")),
            Err(PortError::NotFound(_))
        ));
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
