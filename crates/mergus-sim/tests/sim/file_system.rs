//! The renames of the simulated file system: one step, replacing the target file, moving a
//! directory whole, and a crash before or after it on demand; and its exclusive locks.

use std::path::Path;

use mergus_ports::{FileSystem, PortError};
use mergus_sim::SimFileSystem;

#[cfg(test)]
fn with_temporary() -> SimFileSystem {
    let files = SimFileSystem::new();
    files.create_dir_all(Path::new("/c")).unwrap();
    files
        .write(Path::new("/c/complete.json.tmp"), b"new")
        .unwrap();
    files
}

#[test]
fn sim_file_system_renames_in_one_step() {
    let files = with_temporary();
    files.write(Path::new("/c/complete.json"), b"old").unwrap();
    files
        .rename(
            Path::new("/c/complete.json.tmp"),
            Path::new("/c/complete.json"),
        )
        .unwrap();
    assert_eq!(files.read(Path::new("/c/complete.json")).unwrap(), b"new");
    assert!(!files.exists(Path::new("/c/complete.json.tmp")).unwrap());
    assert!(matches!(
        files.rename(Path::new("/c/missing"), Path::new("/c/other")),
        Err(PortError::NotFound(_))
    ));
    assert!(matches!(
        files.rename(Path::new("/c/complete.json"), Path::new("/none/x")),
        Err(PortError::NotFound(_))
    ));
    assert!(matches!(
        files.rename(Path::new("/c"), Path::new("/d")),
        Err(PortError::Failed(_))
    ));
}

#[test]
fn sim_file_system_crashes_before_a_rename() {
    let files = with_temporary();
    files.crash_before_next_rename();
    let renamed = files.rename(
        Path::new("/c/complete.json.tmp"),
        Path::new("/c/complete.json"),
    );
    assert!(matches!(renamed, Err(PortError::Failed(_))));
    assert!(files.exists(Path::new("/c/complete.json.tmp")).unwrap());
    assert!(!files.exists(Path::new("/c/complete.json")).unwrap());
    files
        .rename(
            Path::new("/c/complete.json.tmp"),
            Path::new("/c/complete.json"),
        )
        .unwrap();
}

#[test]
fn sim_file_system_crashes_after_a_rename() {
    let files = with_temporary();
    files.crash_after_next_rename();
    let renamed = files.rename(
        Path::new("/c/complete.json.tmp"),
        Path::new("/c/complete.json"),
    );
    assert!(matches!(renamed, Err(PortError::Failed(_))));
    assert!(!files.exists(Path::new("/c/complete.json.tmp")).unwrap());
    assert_eq!(files.read(Path::new("/c/complete.json")).unwrap(), b"new");
}

#[test]
fn sim_file_system_lock_is_exclusive_until_dropped() {
    let files = with_temporary();
    let path = Path::new("/c/.latest.lock");
    let held = files.lock(path).unwrap();
    assert!(held.is_some());
    // The lock file exists, as the real one creates it, and no other holder gets the lock.
    assert!(files.exists(path).unwrap());
    assert!(files.lock(path).unwrap().is_none());
    // Another file has its own lock.
    assert!(files.lock(Path::new("/c/other.lock")).unwrap().is_some());
    drop(held);
    assert!(files.lock(path).unwrap().is_some());
    // A lock in a directory that does not exist is not found.
    assert!(matches!(
        files.lock(Path::new("/none/x.lock")),
        Err(PortError::NotFound(_))
    ));
}

#[test]
fn sim_file_system_renames_a_directory_whole() {
    let files = SimFileSystem::new();
    let from = Path::new("/w/runs/r1/candidates/f1");
    files.create_dir_all(&from.join("part")).unwrap();
    files.write(&from.join("complete.json"), b"{}").unwrap();
    files.write(&from.join("part").join("rows"), b"r").unwrap();
    files.create_dir_all(Path::new("/w/candidates")).unwrap();
    let to = Path::new("/w/candidates/f1");

    files.rename_dir(from, to).unwrap();
    assert!(!files.exists(from).unwrap());
    assert_eq!(files.read(&to.join("complete.json")).unwrap(), b"{}");
    assert_eq!(files.read(&to.join("part").join("rows")).unwrap(), b"r");

    // Something at `to` is a conflict, and nothing moves.
    files.create_dir_all(from).unwrap();
    assert!(matches!(
        files.rename_dir(from, to),
        Err(PortError::Conflict(_))
    ));
    assert!(files.exists(from).unwrap());
    assert!(matches!(
        files.rename_dir(Path::new("/w/none"), Path::new("/w/x")),
        Err(PortError::NotFound(_))
    ));
    assert!(matches!(
        files.rename_dir(from, Path::new("/none/f1")),
        Err(PortError::NotFound(_))
    ));
    // A crash before the rename moves nothing.
    files.crash_before_next_rename();
    assert!(
        files
            .rename_dir(from, Path::new("/w/candidates/f2"))
            .is_err()
    );
    assert!(files.exists(from).unwrap());
}
