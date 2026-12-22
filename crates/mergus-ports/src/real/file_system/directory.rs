//! Directories moved in one step, and directory entries flushed to the disk.

use std::fs;
use std::io;
use std::path::Path;

use super::{at, place, shown};
use crate::PortError;

/// Moves the directory `from` to `to`, where nothing may exist, in one rename of the
/// operating system, then on Unix flushes the directories of `to` and `from`, so the move
/// itself is on the disk.
pub(super) fn rename(from: &Path, to: &Path) -> Result<(), PortError> {
    if !from.is_dir() {
        return Err(match from.try_exists() {
            Ok(true) => place("rename", from).failed("it is not a directory"),
            Ok(false) => PortError::NotFound(place("rename", from)),
            Err(error) => at("rename", from)(error),
        });
    }
    // A rename onto an empty directory succeeds on Unix: refuse anything at `to` first. A
    // directory that appears at `to` meanwhile is not empty, which the rename refuses.
    if fs::symlink_metadata(to).is_ok() {
        return Err(PortError::Conflict(shown(to)));
    }
    match fs::rename(from, to) {
        Ok(()) => {}
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::AlreadyExists | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            return Err(PortError::Conflict(shown(to)));
        }
        Err(error) => return Err(at("rename", from)(error)),
    }
    sync_directory(to)?;
    sync_directory(from)
}

/// On Unix, flushes the directory of `path`, so that its new entry is on the disk.
pub(super) fn sync_directory(path: &Path) -> Result<(), PortError> {
    #[cfg(unix)]
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(at("flush", parent))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::real::RealFileSystem;
    use crate::{FileSystem, PortError};

    /// The directory of a new entry is flushed: one that does not exist cannot be.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_does_not_exist_is_not_flushed() {
        let path = std::env::temp_dir()
            .join("mergus-ports-tests-missing")
            .join("file");
        let error = super::sync_directory(&path).unwrap_err();
        assert!(matches!(error, PortError::NotFound(_)), "{error:?}");
    }

    #[test]
    fn real_file_system_renames_a_directory_once() {
        let dir = std::env::temp_dir()
            .join("mergus-ports-tests")
            .join(format!("rename-dir-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        let fs = RealFileSystem;
        let from = dir.join("scratch").join("candidate");
        fs.create_dir_all(&from).unwrap();
        fs.write(&from.join("complete.json"), b"{}").unwrap();
        let to = dir.join("candidates").join("candidate");
        fs.create_dir_all(&dir.join("candidates")).unwrap();

        fs.rename_dir(&from, &to).unwrap();
        assert!(!fs.exists(&from).unwrap());
        assert_eq!(fs.read(&to.join("complete.json")).unwrap(), b"{}");

        // Something at `to`, even an empty directory, is a conflict and stays as it is.
        fs.create_dir_all(&from).unwrap();
        let empty = dir.join("candidates").join("empty");
        fs.create_dir_all(&empty).unwrap();
        for taken in [&to, &empty] {
            assert!(matches!(
                fs.rename_dir(&from, taken),
                Err(PortError::Conflict(_))
            ));
            assert!(fs.exists(&from).unwrap());
        }
        assert!(matches!(
            fs.rename_dir(&dir.join("missing"), &dir.join("other")),
            Err(PortError::NotFound(_))
        ));
        assert!(matches!(
            fs.rename_dir(&from, &dir.join("no").join("parent")),
            Err(PortError::NotFound(_))
        ));
    }
}
