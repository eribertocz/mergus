//! The entries of the local file system: kind, size and modification time.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Entry, EntryKind, Timestamp};

/// The entry at `path`, a symbolic link not followed.
pub(super) fn of(path: &Path) -> io::Result<Entry> {
    let metadata = fs::symlink_metadata(path)?;
    let file_type = metadata.file_type();
    let kind = if file_type.is_symlink() {
        EntryKind::SymbolicLink
    } else if file_type.is_file() {
        EntryKind::File
    } else if file_type.is_dir() {
        EntryKind::Directory
    } else {
        EntryKind::Other
    };
    Ok(Entry {
        kind,
        size: metadata.len(),
        modified: unix_time(metadata.modified()?),
    })
}

/// The [`Timestamp`] of a time of the operating system, before the Unix epoch included.
fn unix_time(time: SystemTime) -> Timestamp {
    let nanos = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i128::try_from(after.as_nanos()).unwrap_or(i128::MAX),
        Err(before) => i128::try_from(before.duration().as_nanos()).map_or(i128::MIN, |n| -n),
    };
    Timestamp::from_unix_nanos(nanos)
}

#[cfg(test)]
mod tests {
    use crate::real::RealFileSystem;
    use crate::{EntryKind, FileSystem, PortError};

    #[test]
    fn real_file_system_describes_entries_without_following_links() {
        let dir = std::env::temp_dir()
            .join("mergus-ports-tests")
            .join(format!("entries-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        let fs = RealFileSystem;
        fs.create_dir_all(&dir.join("folder")).unwrap();
        fs.write(&dir.join("data.csv"), b"a,b\n").unwrap();
        let file = fs.entry(&dir.join("data.csv")).unwrap();
        assert_eq!((file.kind, file.size), (EntryKind::File, 4));
        let now = super::unix_time(std::time::SystemTime::now()).unix_nanos();
        let age = now - file.modified.unix_nanos();
        assert!((0..600_000_000_000).contains(&age), "{age}");
        let folder = fs.entry(&dir.join("folder")).unwrap();
        assert_eq!(folder.kind, EntryKind::Directory);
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
        let before = std::time::UNIX_EPOCH - std::time::Duration::from_nanos(1_500_000_000);
        assert_eq!(super::unix_time(before).unix_nanos(), -1_500_000_000);
    }
}
