//! The backup of a migration, `.mergus/backup/state-<from>/` (MG-REQ-1553.2), and its
//! restore by `migrate --rollback` (MG-REQ-1553.3).
//!
//! The backup holds a copy of each file the migration rewrites, under `files/`, a copy of
//! the ops database, `ops.duckdb`, with its write-ahead log `ops.duckdb.wal` when it has one,
//! and `index.json`, which names the path of each file, its
//! copy, or `null` for a file the migration creates. A migration run again after an
//! interruption adds to the backup the files not yet in it, and keeps the copies it holds.

use mergus_contracts::text;
use std::path::{Path, PathBuf};

use mergus_catalog::STATE_VERSION;
use mergus_ports::{FileSystem, PortError};
use serde_json::{Value, json};

use crate::migration::{Change, Migrated};
use crate::{State, UpkeepError};

/// The directory of the backups in `.mergus/`.
const BACKUPS: &str = "backup";

/// The prefix of the directory of one backup: `state-<from>`.
const PREFIX: &str = "state-";

/// The index of a backup.
const INDEX: &str = "index.json";

/// The copy of the ops database in a backup.
const OPS: &str = "ops.duckdb";

/// The suffix of the write-ahead log DuckDB keeps beside a database file: committed changes
/// not yet in the file, which belong to the database.
const WAL: &str = ".wal";

/// The directory of the copies of the files.
const FILES: &str = "files";

/// One file of a backup: its path, and its copy, `None` when the migration created it.
type Entry = (String, Option<String>);

/// Saves the backup of a migration from the state version `from` that makes `changes`,
/// with a copy of the ops database, and returns its directory.
///
/// # Errors
///
/// Fails with [`UpkeepError::Unwritable`] when the backup cannot be written, and with
/// [`UpkeepError::Unreadable`] when the ops database or the backup there cannot be read.
pub(crate) fn save(
    state: &State<'_>,
    from: u32,
    changes: &[Change<'_, '_>],
) -> Result<PathBuf, UpkeepError> {
    let files = state.ports.files;
    let dir = state.dir.join(BACKUPS).join(format!("{PREFIX}{from}"));
    let (mut entries, mut ops) = read_index(files, &dir)?.unwrap_or_default();
    create(files, &dir.join(FILES))?;
    for change in changes {
        let rewrite = &change.rewrite;
        if entries.iter().any(|(key, _)| *key == rewrite.key) {
            continue;
        }
        let copy = match &rewrite.before {
            Some(bytes) => {
                let name = format!("{FILES}/{}", entries.len());
                put(files, &dir.join(&name), bytes)?;
                Some(name)
            }
            None => None,
        };
        entries.push((rewrite.key.clone(), copy));
    }
    let database = state.ops.database();
    if !ops
        && files
            .exists(&database)
            .map_err(|e| UpkeepError::unreadable(&database, e.text()))?
    {
        copy_ops(files, &database, &dir.join(OPS))?;
        ops = true;
    }
    let index = json!({
        "from": from,
        "files": entries
            .iter()
            .map(|(key, copy)| json!({"path": key, "copy": copy}))
            .collect::<Vec<_>>(),
        "ops": ops.then_some(OPS),
    });
    put(files, &dir.join(INDEX), index.to_string().as_bytes())?;
    Ok(dir)
}

impl State<'_> {
    /// Restores the newest backup, removes the files its migration created, then removes the
    /// backup, which leaves the state at the version it was taken from (MG-REQ-1553.3). With
    /// `dry_run`, only says what it would change. Nothing to restore changes nothing.
    ///
    /// # Errors
    ///
    /// Fails with [`UpkeepError::Unreadable`] when the backup cannot be read, and with
    /// [`UpkeepError::Unwritable`] when a file cannot be restored or removed.
    pub fn restore(&self, dry_run: bool) -> Result<Migrated, UpkeepError> {
        let files = self.ports.files;
        let mut restored = Migrated {
            from: STATE_VERSION,
            to: STATE_VERSION,
            backup: None,
            changed: Vec::new(),
        };
        let Some((from, dir)) = newest(files, &self.dir.join(BACKUPS))? else {
            return Ok(restored);
        };
        let (entries, ops) = read_index(files, &dir)?.unwrap_or_default();
        let database = self.ops.database();
        restored.to = from;
        restored.changed = entries.iter().map(|(key, _)| key.clone()).collect();
        if ops {
            restored.changed.push(database.display().to_string());
        }
        restored.changed.sort();
        if dry_run {
            return Ok(restored);
        }
        put_back(files, &dir, &entries)?;
        if ops {
            copy_ops(files, &dir.join(OPS), &database)?;
        }
        files
            .remove_dir_all(&dir)
            .map_err(|error| UpkeepError::unwritable(&dir, error.text()))?;
        restored.backup = Some(dir);
        Ok(restored)
    }
}

/// Copies the ops database at `from` to `to` with its write-ahead log: the log when `from` has
/// one, and no stale log at `to` when it has none, so that the copy holds every committed
/// change.
fn copy_ops(files: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), UpkeepError> {
    let bytes = files
        .read(from)
        .map_err(|e| UpkeepError::unreadable(from, e.text()))?;
    put(files, to, &bytes)?;
    let (log, copy) = (with_wal(from), with_wal(to));
    match files.read(&log) {
        Ok(bytes) => put(files, &copy, &bytes),
        Err(PortError::NotFound(_)) => match files.remove_file(&copy) {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(UpkeepError::unwritable(&copy, error.text())),
        },
        Err(error) => Err(UpkeepError::unreadable(&log, error.text())),
    }
}

/// The write-ahead log beside the database file `path`: `<path>.wal`.
fn with_wal(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(WAL);
    PathBuf::from(name)
}

/// Puts back each file of `entries` from its copy in the backup `dir`, and removes each file
/// the migration created.
fn put_back(files: &dyn FileSystem, dir: &Path, entries: &[Entry]) -> Result<(), UpkeepError> {
    for (key, copy) in entries {
        let path = Path::new(key);
        match copy {
            Some(copy) => {
                let source = dir.join(copy);
                let bytes = files
                    .read(&source)
                    .map_err(|e| UpkeepError::unreadable(&source, e.text()))?;
                put(files, path, &bytes)?;
            }
            None => match files.remove_file(path) {
                Ok(()) | Err(PortError::NotFound(_)) => {}
                Err(error) => return Err(UpkeepError::unwritable(path, error.text())),
            },
        }
    }
    Ok(())
}

/// The backup of the highest state version in `backups`, with its directory.
fn newest(files: &dyn FileSystem, backups: &Path) -> Result<Option<(u32, PathBuf)>, UpkeepError> {
    let paths = match files.list_dir(backups) {
        Ok(paths) => paths,
        Err(PortError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(UpkeepError::unreadable(backups, error.text())),
    };
    let mut found = None;
    for path in paths {
        let version = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(PREFIX))
            .and_then(|version| version.parse::<u32>().ok());
        let indexed = files
            .exists(&path.join(INDEX))
            .map_err(|error| UpkeepError::unreadable(&path, error.text()))?;
        if let Some(version) = version.filter(|_| indexed)
            && found.as_ref().is_none_or(|(newest, _)| version > *newest)
        {
            found = Some((version, path));
        }
    }
    Ok(found)
}

/// The files and whether the ops database was copied, from the index of the backup `dir`;
/// `None` when it has none.
fn read_index(
    files: &dyn FileSystem,
    dir: &Path,
) -> Result<Option<(Vec<Entry>, bool)>, UpkeepError> {
    let path = dir.join(INDEX);
    let bytes = match files.read(&path) {
        Ok(bytes) => bytes,
        Err(PortError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(UpkeepError::unreadable(&path, error.text())),
    };
    let malformed = || UpkeepError::unreadable(&path, text!("upkeep-index-malformed"));
    let index: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    let entries = index["files"]
        .as_array()
        .ok_or_else(malformed)?
        .iter()
        .map(|entry| {
            let key = entry["path"].as_str().ok_or_else(malformed)?;
            Ok((key.to_owned(), entry["copy"].as_str().map(str::to_owned)))
        })
        .collect::<Result<Vec<_>, UpkeepError>>()?;
    Ok(Some((entries, index["ops"].is_string())))
}

/// Creates the directory `path`.
fn create(files: &dyn FileSystem, path: &Path) -> Result<(), UpkeepError> {
    files
        .create_dir_all(path)
        .map_err(|error| UpkeepError::unwritable(path, error.text()))
}

/// Writes `bytes` at `path` with a temporary file of its own renamed onto it.
fn put(files: &dyn FileSystem, path: &Path, bytes: &[u8]) -> Result<(), UpkeepError> {
    let directory = path.parent().unwrap_or(Path::new(""));
    create(files, directory)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = directory.join(format!(".{name}.tmp"));
    files
        .write(&temporary, bytes)
        .and_then(|()| files.rename(&temporary, path))
        .map_err(|error| UpkeepError::unwritable(path, error.text()))
}
