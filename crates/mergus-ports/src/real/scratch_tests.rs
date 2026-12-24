//! The folder of a test is gone when the test ends, whatever its result.

use std::path::PathBuf;

use crate::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use crate::{Database, DatabaseLocation, Environment, FileSystem, Process, ProcessCommand};

/// Runs a test that makes a folder, holds a database open in it and ends as `passes` says.
/// Returns the folder.
fn folder_of_a_test(passes: bool) -> PathBuf {
    let (sender, receiver) = std::sync::mpsc::channel();
    let ended = std::thread::spawn(move || {
        let folder = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-folders");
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

/// What the probe does with its folder; unset, the probe does nothing.
const PROBE: &str = "MERGUS_FOLDER_PROBE";

/// Leaves a file where its folder was, which cannot be removed as a folder, and fails when it
/// is asked to. It runs in a process of its own.
#[test]
fn probe_that_leaves_its_folder() {
    let Some(asked) = RealEnvironment.var(PROBE) else {
        return;
    };
    let folder = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-folder-probe");
    RealFileSystem.remove_dir_all(&folder).unwrap();
    RealFileSystem.write(&folder, b"").unwrap();
    println!("folder={}", folder.display());
    assert!(asked != "fails", "the failure of the test itself");
}

/// Runs the probe as `asked`: whether it passed, and all it printed.
fn probe(asked: &str) -> (bool, String) {
    let args = [
        "--exact",
        "real::scratch_tests::probe_that_leaves_its_folder",
        "--nocapture",
    ];
    let command = ProcessCommand {
        program: std::env::current_exe().unwrap().display().to_string(),
        args: args.map(str::to_owned).to_vec(),
        current_dir: None,
        env: vec![(PROBE.to_owned(), asked.to_owned())],
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let printed = [output.stdout, output.stderr].concat();
    let printed = String::from_utf8_lossy(&printed).into_owned();
    let (_, folder) = printed.split_once("folder=").unwrap();
    let folder = PathBuf::from(folder.lines().next().unwrap());
    RealFileSystem.remove_file(&folder).unwrap();
    (output.code == Some(0), printed)
}

#[test]
fn a_folder_that_stays_fails_a_test_that_passed() {
    let kept = "its folders cannot be removed";
    let (passed, printed) = probe("passes");
    assert!(!passed && printed.contains(kept), "{printed}");
    // A test that failed keeps its own report.
    let (passed, printed) = probe("fails");
    assert!(!passed && !printed.contains(kept), "{printed}");
    assert!(printed.contains("test result: FAILED"), "{printed}");
}
