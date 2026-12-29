//! The finalizer's part of operations: loading the run's journal and applying retention in one
//! transaction (MG-REQ-1102.3, MG-REQ-1104.2), and loading the journals other runs left
//! (MG-REQ-1102.4), each under its lock (MG-REQ-1102.6).

use std::path::{Path, PathBuf};

use mergus_ports::{Clock, Database, FileSystem, PortError, Timestamp};
use serde_json::Value;

use crate::error::OpsError;
use crate::failing;
use crate::journal::LineKind;
use crate::load::{JournalLines, insert};
use crate::lock::{lock_of, sweep};
use crate::retention;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// What [`recover`] did with the journals other runs left.
#[derive(Debug, Default)]
pub struct Recovery {
    /// The journals loaded, then deleted, in the order loaded.
    pub loaded: Vec<PathBuf>,
    /// The journals kept, with why each could not be loaded.
    pub kept: Vec<(PathBuf, OpsError)>,
    /// The journals skipped because a live command holds their lock.
    pub skipped: Vec<PathBuf>,
}

/// Loads every journal of the work folder of `settings` but that of `own_run_id`, oldest
/// first by modification time, each in its own transaction, and deletes each one loaded
/// (MG-REQ-1102.4). It takes the lock of each journal before loading it, skips a journal
/// whose lock is held, and keeps the lock until the journal is deleted; it then deletes the
/// free lock files that have no journal and are more than 24 hours old
/// (MG-REQ-1102.6). A journal that fails to load is kept.
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the directory cannot be listed, and with the error of
/// [`OpsStore::open`] when operations cannot be opened; every journal is then kept.
pub fn recover(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    own_run_id: &str,
    clock: &dyn Clock,
) -> Result<Recovery, OpsError> {
    let dir = settings.journals();
    let listed = match files.list_dir(&dir) {
        Ok(listed) => listed,
        Err(PortError::NotFound(_)) => return Ok(Recovery::default()),
        Err(source) => {
            return Err(OpsError::File {
                path: dir.display().to_string(),
                source,
            });
        }
    };
    let own = settings.journal(own_run_id);
    let own_lock = settings.journal_lock(own_run_id);
    let others: Vec<PathBuf> = listed
        .into_iter()
        .filter(|path| *path != own_lock)
        .collect();
    sweep(files, &others, clock.now());
    let mut journals: Vec<(Timestamp, PathBuf)> = others
        .into_iter()
        .filter(|path| *path != own && path.extension().is_some_and(|ext| ext == "jsonl"))
        .map(|path| {
            let modified = files
                .entry(&path)
                .map_or(Timestamp::from_unix_nanos(i128::MIN), |entry| {
                    entry.modified
                });
            (modified, path)
        })
        .collect();
    journals.sort();
    let mut recovery = Recovery::default();
    if journals.is_empty() {
        return Ok(recovery);
    }
    let mut store = OpsStore::open(database, files, settings, clock)?;
    for (_, path) in journals {
        load_locked((files, settings), &mut store, path, &mut recovery);
    }
    Ok(recovery)
}

/// Loads the journal at `path` under its lock, then deletes it, recording what happened in
/// `recovery`: skipped when a live command holds the lock, kept when it fails to load. A
/// journal gone once the lock is taken was loaded by its owner meanwhile: it is not recorded,
/// and the lock file this call created is deleted.
fn load_locked(
    (files, settings): (&dyn FileSystem, &OpsSettings),
    store: &mut OpsStore,
    path: PathBuf,
    recovery: &mut Recovery,
) {
    let lock_path = lock_of(&path);
    let lock = match files.lock(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return recovery.skipped.push(path),
        Err(source) => {
            let path_shown = lock_path.display().to_string();
            let error = OpsError::File {
                path: path_shown,
                source,
            };
            return recovery.kept.push((path, error));
        }
    };
    if !files.exists(&path).unwrap_or(true) {
        drop(lock);
        let _ = files.remove_file(&lock_path);
        return;
    }
    let loaded = read(files, &path).and_then(|journal| {
        store.transaction(|store| insert(store, &journal))?;
        failing::keep(files, settings, &journal);
        Ok(())
    });
    match loaded {
        Ok(()) => {
            let _ = files.remove_file(&path);
            recovery.loaded.push(path);
        }
        Err(error) => recovery.kept.push((path, error)),
    }
    drop(lock);
}

/// Reads and parses the journal at `path`.
fn read(files: &dyn FileSystem, path: &Path) -> Result<JournalLines, OpsError> {
    let shown = path.display().to_string();
    let bytes = files.read(path).map_err(|source| OpsError::File {
        path: shown.clone(),
        source,
    })?;
    JournalLines::parse(&shown, &String::from_utf8_lossy(&bytes))
}

/// The run's journal loaded into operations and retention applied, in a transaction not
/// yet committed.
pub struct Prepared {
    store: OpsStore,
    lines: JournalLines,
    expired: Vec<String>,
}

/// Opens operations and, in one transaction, loads the journal at `journal` with the
/// lines `pending` the caller is about to append to it, then applies the retention of
/// `settings`, when it has one (MG-REQ-1102.3, MG-REQ-1104.2). The caller appends `pending`, then
/// commits with [`Prepared::commit`].
///
/// # Errors
///
/// Fails when the journal cannot be read or loaded, or operations cannot be opened or
/// written; nothing is written then (MG-REQ-0277.1).
pub fn prepare(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    journal: &Path,
    pending: &[(LineKind, Value)],
    clock: &dyn Clock,
) -> Result<Prepared, OpsError> {
    let mut lines = read(files, journal)?;
    for (kind, data) in pending {
        lines.push(*kind, data);
    }
    let mut store = OpsStore::open(database, files, settings, clock)?;
    let expired = store.begun(|store| {
        insert(store, &lines)?;
        match settings.retention {
            Some(retention) => retention::apply(store, retention, clock.now()),
            None => Ok(Vec::new()),
        }
    })?;
    Ok(Prepared {
        store,
        lines,
        expired,
    })
}

impl Prepared {
    /// Commits the transaction, keeps the failing rows of the run in the work folder, and returns
    /// the runs whose detail retention removed.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::Database`] when the commit fails; nothing is written then.
    pub fn commit(
        mut self,
        files: &dyn FileSystem,
        settings: &OpsSettings,
    ) -> Result<Vec<String>, OpsError> {
        self.store.commit()?;
        failing::keep(files, settings, &self.lines);
        Ok(self.expired)
    }
}

/// Deletes the journal at `journal`, once loaded, and the log files and failing rows of
/// `expired` (MG-REQ-1102.3, MG-REQ-1103.3, MG-REQ-0536.3). A file that cannot be deleted is left: a journal loaded
/// again replaces its rows (MG-REQ-1102.4).
pub fn clean(files: &dyn FileSystem, settings: &OpsSettings, journal: &Path, expired: &[String]) {
    let _ = files.remove_file(journal);
    for run_id in expired {
        let _ = files.remove_file(&settings.log(run_id));
        failing::expire(files, settings, run_id);
    }
}
