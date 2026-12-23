//! The folders the tests of every crate write in. Each crate includes this file.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealRandom};
use mergus_ports::{FileSystem, Random};

/// The folders one test made, removed when its thread ends.
struct Folders(RefCell<Vec<PathBuf>>);

impl Drop for Folders {
    fn drop(&mut self) {
        for folder in self.0.borrow().iter() {
            // A test may have removed its folder itself.
            let _ = RealFileSystem.remove_dir_all(folder);
        }
    }
}

thread_local! {
    static FOLDERS: Folders = const { Folders(RefCell::new(Vec::new())) };
}

/// Creates a new, empty folder under `base` whose name starts with `name`.
///
/// It belongs to the test that asks for it and is removed when that test ends, also when it
/// fails. A test has a thread of its own, and the values of a thread are dropped after every
/// variable of its test: each connection to a file of the folder is closed by then, as
/// Windows requires.
pub fn new_in(base: impl AsRef<Path>, name: &str) -> PathBuf {
    let id = RealRandom::new().next_u64();
    let folder = base.as_ref().join(format!("{name}-{id:016x}"));
    RealFileSystem.create_dir_all(&folder).unwrap();
    FOLDERS.with(|folders| folders.0.borrow_mut().push(folder.clone()));
    folder
}
