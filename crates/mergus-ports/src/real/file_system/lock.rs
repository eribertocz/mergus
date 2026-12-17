//! The operating-system locks of the local file system.

use std::fs;
use std::path::Path;

use super::super::port_error;
use super::shown;
use crate::{FileLock, PortError};

/// Takes the operating-system lock of the file at `path` without waiting, creating the file
/// first when `create` is true; `None` when another holder has it.
pub(super) fn try_lock(path: &Path, create: bool) -> Result<Option<FileLock>, PortError> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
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
