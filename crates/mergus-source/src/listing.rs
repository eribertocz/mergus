//! The files of a file table (MG-REQ-0452).

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_ports::{EntryKind, FileSystem, PortError};

use crate::glob::matches;

/// One file of a table (MG-REQ-0452.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedFile {
    /// Its path relative to the location, separated by `/`.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its modification time in whole seconds since the Unix epoch, UTC, truncated.
    pub modified: i64,
}

/// The files of a table, in the order of their relative paths (MG-REQ-0452.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The globs of the table's `path`.
    pub globs: Vec<String>,
    /// The files, ordered by relative path compared byte by byte.
    pub files: Vec<ListedFile>,
}

impl Listing {
    /// The line of the report when no file matches: `no files match <globs>`, the globs
    /// joined by `, ` (MG-REQ-0452.5); `None` when some file matches.
    #[must_use]
    pub fn report(&self) -> Option<Text> {
        self.files
            .is_empty()
            .then(|| text!("source-no-files", globs = self.globs.join(", ")))
    }
}

/// Why the files of a table could not be listed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ListingError {
    /// The `location` does not exist or is not a directory (`MG-0414`, MG-REQ-0452.5).
    NotADirectory {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The location, as the source file gives it.
        location: String,
    },
    /// The file system failed.
    Port(#[from] PortError),
}

impl ListingError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); that of its port
    /// error for a port failure, `None` when it has none (MG-REQ-0153).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NotADirectory { .. } => Some("MG-0414"),
            Self::Port(error) => error.code(),
        }
    }
}

impl Told for ListingError {
    fn text(&self) -> Text {
        match self {
            Self::NotADirectory {
                source_name,
                table,
                location,
            } => text!("source-not-a-directory", location, table, source_name),
            Self::Port(error) => error.text(),
        }
    }
}

displayed!(ListingError);

/// The table whose files are listed: its source, its name, its location as written and
/// the directory it names.
#[derive(Clone, Copy, Debug)]
pub struct FileTable<'a> {
    /// The source.
    pub source_name: &'a str,
    /// The declared table.
    pub table: &'a str,
    /// The `location` of the source, as written, for the error.
    pub location: &'a str,
    /// The directory `location` names, resolved against the project root.
    pub directory: &'a Path,
}

/// Lists the regular files under the table's directory whose relative path matches one of
/// `globs` (MG-REQ-0452). A file or directory whose name starts with `.` or `_` is skipped
/// with everything under it, as is the `~$` file Excel leaves beside an open workbook
/// (MG-REQ-0461.2), and symbolic links are neither listed nor followed, the
/// directory itself included.
///
/// # Errors
///
/// Fails with [`ListingError::NotADirectory`] when the directory does not exist or is not a
/// directory, and with [`ListingError::Port`] when the file system fails.
pub fn list_files(
    fs: &dyn FileSystem,
    table: FileTable<'_>,
    globs: &[String],
) -> Result<Listing, ListingError> {
    let not_a_directory = || ListingError::NotADirectory {
        source_name: table.source_name.to_owned(),
        table: table.table.to_owned(),
        location: table.location.to_owned(),
    };
    match fs.entry(table.directory) {
        Ok(entry) if entry.kind == EntryKind::Directory => {}
        Ok(_) | Err(PortError::NotFound(_)) => return Err(not_a_directory()),
        Err(other) => return Err(other.into()),
    }
    let mut files = Vec::new();
    walk(fs, table.directory, "", globs, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(Listing {
        globs: globs.to_vec(),
        files,
    })
}

/// Adds to `files` the matching files under `directory`, whose path relative to the
/// location is `prefix`.
fn walk(
    fs: &dyn FileSystem,
    directory: &Path,
    prefix: &str,
    globs: &[String],
    files: &mut Vec<ListedFile>,
) -> Result<(), PortError> {
    for child in fs.list_dir(directory)? {
        let Some(name) = child.file_name().map(|name| name.to_string_lossy()) else {
            continue;
        };
        // Excel leaves `~$<name>` beside an open workbook (MG-REQ-0461.2).
        if name.starts_with(['.', '_']) || name.starts_with("~$") {
            continue;
        }
        let relative = if prefix.is_empty() {
            name.into_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let entry = fs.entry(&child)?;
        match entry.kind {
            EntryKind::Directory => walk(fs, &child, &relative, globs, files)?,
            EntryKind::File if globs.iter().any(|glob| matches(glob, &relative)) => {
                files.push(ListedFile {
                    path: relative,
                    size: entry.size,
                    modified: seconds(entry.modified.unix_nanos()),
                });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whole seconds of `nanos`, truncated toward the past.
fn seconds(nanos: i128) -> i64 {
    let whole = nanos.div_euclid(1_000_000_000);
    i64::try_from(whole).unwrap_or(if whole < 0 { i64::MIN } else { i64::MAX })
}

/// The hive partitions of a file's relative path: each `name=value` directory, in the order
/// of the path, as its name and its value, the text after the first `=` (MG-REQ-0452.6). Each
/// is a `VARCHAR` column whose raw name is given by MG-REQ-0455, after the file's fields.
#[must_use]
pub fn hive_partitions(path: &str) -> Vec<(String, String)> {
    let mut directories: Vec<&str> = path.split('/').collect();
    directories.pop();
    directories
        .iter()
        .filter_map(|directory| directory.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}
