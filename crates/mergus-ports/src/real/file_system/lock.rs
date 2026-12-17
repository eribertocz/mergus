//! The operating-system locks of the local file system.

use std::fs;
use std::path::Path;

use super::super::port_error;
use super::shown;
use crate::{FileLock, PortError};

/// Takes the operating-system lock of the file at `path` without waiting, creating the file
/// first when `create` is true; `None` when another holder has it. Without `create`, the file
/// is opened for reading only, so testing a lock never writes.
pub(super) fn try_lock(path: &Path, create: bool) -> Result<Option<FileLock>, PortError> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .truncate(false)
        .open(path)
        .map_err(|error| port_error(&shown(path), &error))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(FileLock::new(Box::new(file)))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(port_error(&shown(path), &error)),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::real::RealFileSystem;
    use crate::{FileSystem, PortError};

    #[test]
    fn mg_req_1316_lock_existing_reads_only_and_creates_nothing() {
        let dir = std::env::temp_dir()
            .join("mergus-ports-tests")
            .join(format!("lock-existing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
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
}
