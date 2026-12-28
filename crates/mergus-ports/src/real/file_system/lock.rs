//! The operating-system locks of the local file system.

use std::fs;
use std::path::Path;

use super::at;
use crate::{FileLock, Operation, PortError};

/// Takes the operating-system lock of the file at `path` without waiting, creating the file
/// first when `create` is true; `None` when another holder has it. Without `create`, the file
/// is opened for reading only, so testing a lock never writes.
pub(super) fn try_lock(path: &Path, create: bool) -> Result<Option<FileLock>, PortError> {
    Ok(hold(path, create)?.map(|held| FileLock::new(Box::new(held))))
}

/// A file whose lock this process has.
struct Held(fs::File);

impl Drop for Held {
    /// Unlocks the file itself, not only this handle: on Unix, a child process that another
    /// thread starts holds a copy of the handle until it runs its program, and closing one
    /// copy would leave the lock taken. An error leaves the lock to the close that follows.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Takes the lock for [`try_lock`].
fn hold(path: &Path, create: bool) -> Result<Option<Held>, PortError> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .truncate(false)
        .open(path)
        .map_err(at(Operation::Lock, path))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Held(file))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(at(Operation::Lock, path)(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::real::RealFileSystem;
    use crate::{FileSystem, PortError};

    #[test]
    fn mg_req_1316_lock_existing_reads_only_and_creates_nothing() {
        let dir = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-lock-existing");
        let fs_port = RealFileSystem;
        let missing = dir.join("missing.lock");
        assert!(matches!(
            fs_port.lock_existing(&missing),
            Err(PortError::NotFound(_))
        ));
        assert!(!missing.exists());
        // A lock file that cannot be written is still tested: it is opened for reading.
        let path = dir.join("run.lock");
        fs::write(&path, b"").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        let held = fs_port.lock_existing(&path).unwrap();
        assert!(held.is_some());
        assert!(fs_port.lock_existing(&path).unwrap().is_none());
        drop(held);
        assert!(fs_port.lock_existing(&path).unwrap().is_some());
    }

    #[test]
    fn mg_req_1316_a_dropped_lock_is_free_while_a_copy_of_its_file_is_open() {
        let dir = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-lock-copy");
        let path = dir.join("run.lock");
        for create in [true, false] {
            let held = super::hold(&path, create).unwrap().unwrap();
            // The copy that a new child process has until it runs its program.
            let copy = held.0.try_clone().unwrap();
            assert!(RealFileSystem.lock(&path).unwrap().is_none());
            drop(held);
            assert!(RealFileSystem.lock(&path).unwrap().is_some());
            drop(copy);
        }
    }
}
