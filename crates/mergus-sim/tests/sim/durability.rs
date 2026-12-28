//! MG-REQ-0118: the simulated file system and object store model durability. Written bytes
//! stay volatile until synced, a new or renamed entry until its directory is synced, a crash
//! drops what is volatile and may keep a prefix of the last write, and any write may fail with
//! a full disk.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use mergus_ports::{FileSystem, ObjectStore, PortError};
use mergus_sim::{
    ClockFaults, CrashingObjectStore, FileSystemFaults, ObjectStoreFaults, Rate, SimClock,
    SimCrash, SimFileSystem, SimObjectStore,
};

/// A file system whose directory `/d` is on the disk: `write_new` flushes the root, which
/// lists `d`.
#[cfg(test)]
fn with_directory(files: SimFileSystem) -> SimFileSystem {
    files.create_dir_all(Path::new("/d")).unwrap();
    files.write_new(Path::new("/ready"), b"").unwrap();
    files
}

#[cfg(test)]
fn path(text: &str) -> &Path {
    Path::new(text)
}

/// Bytes stay volatile until the file is synced, a new file until its directory is.
#[cfg(test)]
fn unsynced_bytes_and_entries_are_lost(seed: u64) -> Vec<u8> {
    let files = with_directory(SimFileSystem::new());
    files.write(path("/d/a"), b"one").unwrap();
    files.sync_file(path("/d/a")).unwrap();
    files.write(path("/d/removed"), b"kept").unwrap();
    files.sync_file(path("/d/removed")).unwrap();
    files.remove_file(path("/d/removed")).unwrap();
    // Syncing a file syncs its directory: entries created after it are volatile.
    files.write(path("/d/new"), b"x").unwrap();
    let mut stream = files.create(path("/d/stream")).unwrap();
    stream.write_all(b"streamed").unwrap();
    stream.flush().unwrap();
    drop(stream);
    // The last write, after which the process dies.
    files.write(path("/d/a"), b"two").unwrap();
    assert_eq!(files.read(path("/d/a")).unwrap(), b"two");
    files.crash(seed);
    assert!(!files.exists(path("/d/new")).unwrap(), "seed {seed}");
    assert!(!files.exists(path("/d/stream")).unwrap(), "seed {seed}");
    // The removal was not on the disk either.
    assert_eq!(files.read(path("/d/removed")).unwrap(), b"kept");
    assert!(files.exists(path("/ready")).unwrap());
    files.read(path("/d/a")).unwrap()
}

/// A rename is on the disk in the directory of its target, which the port flushes; the
/// directory it left keeps the old entry until it is flushed too.
#[cfg(test)]
fn renames_are_volatile_until_their_directory_is_synced() {
    let files = with_directory(SimFileSystem::new());
    files.create_dir_all(path("/d/e")).unwrap();
    files.write(path("/d/tmp"), b"pointer").unwrap();
    files.rename(path("/d/tmp"), path("/d/pointer")).unwrap();
    files.write(path("/d/e/moved"), b"m").unwrap();
    files.sync_file(path("/d/e/moved")).unwrap();
    files.write_new(path("/d/marker"), b"").unwrap();
    files.rename(path("/d/e/moved"), path("/d/moved")).unwrap();
    files.crash(1);
    assert_eq!(files.read(path("/d/pointer")).unwrap(), b"pointer");
    assert!(!files.exists(path("/d/tmp")).unwrap());
    assert_eq!(files.read(path("/d/moved")).unwrap(), b"m");
    // `/d/e` was not flushed after the rename: its entry is back.
    assert_eq!(files.read(path("/d/e/moved")).unwrap(), b"m");
}

/// A directory is on the disk once created, as the port flushes its parent; a file in it
/// only once synced.
#[cfg(test)]
fn new_directories_are_durable() {
    let files = with_directory(SimFileSystem::new());
    files.create_dir_all(path("/d/fresh/inner")).unwrap();
    files.write(path("/d/fresh/inner/file"), b"f").unwrap();
    files.write(path("/d/fresh/inner/synced"), b"s").unwrap();
    files.sync_file(path("/d/fresh/inner/synced")).unwrap();
    files.write(path("/d/fresh/inner/file"), b"g").unwrap();
    files.crash(2);
    assert!(files.exists(path("/d/fresh/inner")).unwrap());
    assert_eq!(files.read(path("/d/fresh/inner/synced")).unwrap(), b"s");
    // Its entry is on the disk, its bytes are not: what is left is a prefix of the last write.
    let left = files.read(path("/d/fresh/inner/file")).unwrap();
    assert!(b"g".starts_with(&left), "{left:?}");
}

/// Writes fail with a full disk where the seed says, and leave nothing behind.
#[cfg(test)]
fn writes_fail_with_a_full_disk() {
    let full = SimFileSystem::with_faults(
        3,
        FileSystemFaults {
            full_disk: Rate::ALWAYS,
        },
    );
    full.create_dir_all(path("/d")).unwrap();
    let full_disk = |result: Result<(), PortError>| matches!(result, Err(PortError::StorageFull(cause)) if matches!(&cause.detail, Some(mergus_ports::Said::Verbatim(said)) if said.contains("no space left")));
    assert!(full_disk(full.write(path("/d/a"), b"x")));
    assert!(full_disk(full.write_new(path("/d/b"), b"x")));
    assert!(!full.exists(path("/d/a")).unwrap());
    assert!(!full.exists(path("/d/b")).unwrap());
    let stream = full.create(path("/d/c"));
    let failed = match stream {
        Err(error) => full_disk(Err(error)),
        Ok(mut stream) => stream.write_all(b"x").is_err(),
    };
    assert!(failed);
    let half = |seed| {
        let files = SimFileSystem::with_faults(
            seed,
            FileSystemFaults {
                full_disk: Rate::per_million(500_000),
            },
        );
        (0..16)
            .map(|index| files.write(path(&format!("/{index}")), b"x").is_ok())
            .collect::<Vec<_>>()
    };
    assert_eq!(half(4), half(4));
    assert!(half(4).contains(&true) && half(4).contains(&false));
}

/// A completed put is on the disk: a crash after it keeps the object.
#[cfg(test)]
fn completed_puts_survive_a_crash() {
    let clock = Arc::new(SimClock::new(
        1,
        mergus_ports::Timestamp::from_unix_nanos(0),
        ClockFaults::default(),
    ));
    let inner = Arc::new(SimObjectStore::new(1, ObjectStoreFaults::default(), clock));
    let crash = Arc::new(SimCrash::at(1));
    let store = CrashingObjectStore::new(Arc::clone(&inner) as Arc<dyn ObjectStore>, crash);
    store.put("a", b"x").unwrap();
    assert!(store.put("b", b"y").is_err());
    assert_eq!(inner.get("a").unwrap(), b"x");
    assert!(inner.get("b").is_err());
}

#[test]
fn mg_req_0118_simulated_storage_loses_unsynced_writes() {
    let kept: BTreeSet<Vec<u8>> = (0..64).map(unsynced_bytes_and_entries_are_lost).collect();
    // The old synced bytes, or a prefix of the last write: a torn write.
    for contents in &kept {
        assert!(
            contents == b"one" || b"two".starts_with(contents),
            "{contents:?}"
        );
    }
    assert!(kept.contains(b"one".as_slice()));
    assert!(
        kept.iter()
            .any(|contents| contents.len() < 3 && contents != b"one")
    );
    assert_eq!(
        unsynced_bytes_and_entries_are_lost(9),
        unsynced_bytes_and_entries_are_lost(9)
    );
    renames_are_volatile_until_their_directory_is_synced();
    new_directories_are_durable();
    writes_fail_with_a_full_disk();
    completed_puts_survive_a_crash();
}
