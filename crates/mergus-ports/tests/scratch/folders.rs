//! The folders a test made, removed when it ends. The tests of `xtask` include this file too,
//! so it names no crate.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Once;

/// Removes a folder, or says why it cannot. A folder that is not there is removed.
pub type Remove = fn(&Path) -> Result<(), String>;

/// The folders of the test of this thread.
struct Folders(RefCell<Vec<(PathBuf, Remove)>>);

thread_local! {
    static FOLDERS: Folders = const { Folders(RefCell::new(Vec::new())) };
    /// Whether the test of this thread has panicked.
    static FAILED: Cell<bool> = const { Cell::new(false) };
}

impl Drop for Folders {
    /// A folder that stays, as one with an open file does on Windows, fails a test that passed.
    /// The test has already returned, so the failure ends its process. A test that failed keeps
    /// its own report.
    fn drop(&mut self) {
        let kept: Vec<_> = self
            .0
            .take()
            .iter()
            .filter_map(|(folder, remove)| {
                let error = remove(folder).err()?;
                Some(format!("{}: {error}", folder.display()))
            })
            .collect();
        assert!(
            kept.is_empty() || FAILED.get(),
            "a test ended and its folders cannot be removed: {kept:?}"
        );
    }
}

/// Removes `folder` with `remove` when the test of this thread ends, passed or failed.
///
/// A test has a thread of its own, and the values of a thread are dropped after every variable
/// of its test: each connection to a file of the folder is closed by then. A test that starts
/// threads joins them before it ends. A library loaded from the folder is never unloaded, and
/// Windows cannot delete it: such a folder is not made here, it has a fixed name and stays.
pub fn remove_at_the_end(folder: PathBuf, remove: Remove) {
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            FAILED.set(true);
            report(panic);
        }));
    });
    FOLDERS.with(|folders| folders.0.borrow_mut().push((folder, remove)));
}
