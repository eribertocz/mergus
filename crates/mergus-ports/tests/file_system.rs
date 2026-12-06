//! Tests of the entries of the real `FileSystem`: kind, size and modification time, a
//! symbolic link not followed.

use std::path::PathBuf;

use mergus_ports::real::RealFileSystem;
use mergus_ports::{EntryKind, FileSystem, PortError};

/// An empty directory of this test under the system's temporary directory.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("mergus-ports-entries")
        .join(format!("{name}-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn real_file_system_describes_entries_without_following_links() {
    let dir = scratch("entries");
    let fs = RealFileSystem;
    fs.write(&dir.join("data.csv"), b"a,b\n").unwrap();
    fs.create_dir_all(&dir.join("folder")).unwrap();
    let file = fs.entry(&dir.join("data.csv")).unwrap();
    assert_eq!((file.kind, file.size), (EntryKind::File, 4));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let age = i128::try_from(now).unwrap() - file.modified.unix_nanos();
    assert!((0..600_000_000_000).contains(&age), "{age}");
    assert_eq!(
        fs.entry(&dir.join("folder")).unwrap().kind,
        EntryKind::Directory
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("data.csv"), dir.join("link.csv")).unwrap();
        let link = fs.entry(&dir.join("link.csv")).unwrap();
        assert_eq!(link.kind, EntryKind::SymbolicLink);
    }
    assert!(matches!(
        fs.entry(&dir.join("missing")),
        Err(PortError::NotFound(_))
    ));
}
