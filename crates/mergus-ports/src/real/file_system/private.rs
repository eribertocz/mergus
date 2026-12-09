//! A directory readable and writable only by the running user (MG-REQ-1053.2).

use std::fs;
use std::path::Path;

/// Creates the parents of `path` as `create_dir_all` does, then `path` itself with mode
/// `0700` on Unix, and gives that mode to a directory already there.
pub(super) fn create(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    private_dir(path)
}

/// Creates the directory `path` readable and writable only by the running user, or gives
/// that mode to the directory already there.
#[cfg(unix)]
fn private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        }
        result => result,
    }
}

/// Creates the directory `path`: without Unix modes, it inherits the access list of its
/// parent.
#[cfg(not(unix))]
fn private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)
}
