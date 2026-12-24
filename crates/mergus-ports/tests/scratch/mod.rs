//! The folders the tests of every crate write in. Each crate includes this file.

mod folders;

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealRandom};
use mergus_ports::{FileSystem, PortError, Random};

/// Creates a new, empty folder under `base` whose name starts with `name`. It belongs to the
/// test that asks for it, and is removed when that test ends, passed or failed.
pub fn new_in(base: impl AsRef<Path>, name: &str) -> PathBuf {
    let id = RealRandom::new().next_u64();
    let folder = base.as_ref().join(format!("{name}-{id:016x}"));
    RealFileSystem.create_dir_all(&folder).unwrap();
    folders::remove_at_the_end(folder.clone(), remove);
    folder
}

fn remove(folder: &Path) -> Result<(), String> {
    match RealFileSystem.remove_dir_all(folder) {
        Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}
