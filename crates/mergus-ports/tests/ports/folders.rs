//! The folder of a test is gone when the test ends, whatever its result.

use std::path::PathBuf;

use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, FileSystem};

/// Runs a test that makes a folder, holds a database open in it and ends as `passes` says.
/// Returns the folder.
#[cfg(test)]
fn folder_of_a_test(passes: bool) -> PathBuf {
    let (sender, receiver) = std::sync::mpsc::channel();
    let ended = std::thread::spawn(move || {
        let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-folders");
        let location = DatabaseLocation::File(folder.join("open.duckdb"));
        let _open = RealDatabase::new(&folder).connect(&location).unwrap();
        assert!(RealFileSystem.exists(&folder.join("open.duckdb")).unwrap());
        sender.send(folder).unwrap();
        assert!(passes, "this test fails");
    })
    .join();
    assert_eq!(ended.is_ok(), passes);
    receiver.recv().unwrap()
}

#[test]
fn a_test_leaves_no_folder_when_it_passes_or_fails() {
    for passes in [true, false] {
        let folder = folder_of_a_test(passes);
        assert!(!RealFileSystem.exists(&folder).unwrap(), "{passes}");
    }
}
