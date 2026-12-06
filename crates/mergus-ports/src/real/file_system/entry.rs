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
