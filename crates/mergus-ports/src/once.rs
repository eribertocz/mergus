//! Ports that do the same work once: the files of a project are read once, and their SQL is
//! parsed once, however many checks of one command need them (MG-REQ-1355.1).

use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::{Entry, FileLock, FileSystem, PortError, SeekRead, SqlParser};

/// What `kept` holds. A panic of another thread leaves whole entries, which stay valid.
fn held<T>(kept: &Mutex<T>) -> MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A file system that reads each file `is_kept` accepts once and answers the next reads from
/// memory, until the file is changed through it or [`ReadOnce::forget`] is called. Everything
/// else goes to the file system it wraps.
pub struct ReadOnce<'a> {
    files: &'a dyn FileSystem,
    is_kept: fn(&Path) -> bool,
    kept: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
}

impl<'a> ReadOnce<'a> {
    /// `files`, with the files `is_kept` accepts read once.
    #[must_use]
    pub fn new(files: &'a dyn FileSystem, is_kept: fn(&Path) -> bool) -> Self {
        Self {
            files,
            is_kept,
            kept: Mutex::default(),
        }
    }

    /// Forgets every file: the next read of each goes to the file system.
    pub fn forget(&self) {
        held(&self.kept).clear();
    }

    /// Forgets the file at `path`, which a caller is about to change.
    fn change(&self, path: &Path) {
        held(&self.kept).remove(path);
    }
}

impl FileSystem for ReadOnce<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        if !(self.is_kept)(path) {
            return self.files.read(path);
        }
        if let Some(contents) = held(&self.kept).get(path) {
            return Ok(contents.clone());
        }
        let contents = self.files.read(path)?;
        held(&self.kept).insert(path.to_path_buf(), contents.clone());
        Ok(contents)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        if (self.is_kept)(path) {
            return Ok(Box::new(Cursor::new(self.read(path)?)));
        }
        self.files.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        self.change(path);
        self.files.create(path)
    }

    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.sync_file(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.change(path);
        self.files.write(path, contents)
    }

    fn append(&self, path: &Path, length: u64, contents: &[u8]) -> Result<(), PortError> {
        self.change(path);
        self.files.append(path, length, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.change(path);
        self.files.write_new(path, contents)
    }

    fn write_new_program(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.change(path);
        self.files.write_new_program(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.files.lock(path)
    }

    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.files.lock_existing(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.change(path);
        self.files.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.forget();
        self.files.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.change(from);
        self.change(to);
        self.files.rename(from, to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.forget();
        self.files.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.create_dir_all(path)
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        self.files.create_private_dir(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.files.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.files.exists(path)
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, PortError> {
        self.files.canonicalize(path)
    }

    fn disk(&self, path: &Path) -> crate::Disk {
        self.files.disk(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.files.entry(path)
    }
}

/// A parser that parses each text once and answers the next calls from memory, until
/// [`ParseOnce::forget`] is called.
pub struct ParseOnce<'a> {
    parser: &'a dyn SqlParser,
    statements: Mutex<BTreeMap<String, String>>,
    select_lists: Mutex<BTreeMap<String, String>>,
}

impl<'a> ParseOnce<'a> {
    /// `parser`, with each text parsed once.
    #[must_use]
    pub fn new(parser: &'a dyn SqlParser) -> Self {
        Self {
            parser,
            statements: Mutex::default(),
            select_lists: Mutex::default(),
        }
    }

    /// Forgets every tree: the next call of each text goes to the parser.
    pub fn forget(&self) {
        held(&self.statements).clear();
        held(&self.select_lists).clear();
    }
}

/// The tree of `text` in `kept`, or the one `parse` gives, which `kept` then holds.
fn once(
    kept: &Mutex<BTreeMap<String, String>>,
    text: &str,
    parse: impl FnOnce(&str) -> Result<String, PortError>,
) -> Result<String, PortError> {
    if let Some(tree) = held(kept).get(text) {
        return Ok(tree.clone());
    }
    let tree = parse(text)?;
    held(kept).insert(text.to_owned(), tree.clone());
    Ok(tree)
}

impl SqlParser for ParseOnce<'_> {
    fn parse(&self, sql: &str) -> Result<String, PortError> {
        once(&self.statements, sql, |sql| self.parser.parse(sql))
    }

    fn parse_select_list(&self, expression: &str) -> Result<String, PortError> {
        once(&self.select_lists, expression, |expression| {
            self.parser.parse_select_list(expression)
        })
    }
}
