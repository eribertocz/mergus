//! The lock of a journal, `journal/<run_id>.lock` (MG-REQ-1102.6): its owner holds it from
//! before it creates its journal until its finalizer ends, so no other command loads that
//! journal while it is written.

use std::path::{Path, PathBuf};

use mergus_ports::{FileLock, FileSystem, PortError, Timestamp};

use crate::error::OpsError;
use crate::settings::OpsSettings;

/// How old a free lock file with no journal must be before recovery deletes it, in
/// nanoseconds: 24 hours (MG-REQ-1102.6).
const STALE_NANOS: i128 = 24 * 3600 * 1_000_000_000;

/// The lock of the journal of a run, held by its owner.
pub struct JournalLock {
    path: PathBuf,
    held: FileLock,
}

impl JournalLock {
    /// Takes the lock of the journal of `run_id`, creating the journal directory when it is
    /// missing; `None` when another holder has it.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when the directory or the lock file cannot be created.
    pub fn take(
        files: &dyn FileSystem,
        settings: &OpsSettings,
        run_id: &str,
    ) -> Result<Option<Self>, OpsError> {
        let path = settings.journal_lock(run_id);
        let failed = |source| OpsError::File {
            path: path.display().to_string(),
            source,
        };
        files.create_dir_all(&settings.journals()).map_err(failed)?;
        let held = files.lock(&path).map_err(failed)?;
        Ok(held.map(|held| Self { path, held }))
    }

    /// Releases the lock, then deletes its file: only its owner deletes it (MG-REQ-1102.6).
    pub fn release(self, files: &dyn FileSystem) {
        let Self { path, held } = self;
        drop(held);
        // A lock file left behind is free; recovery deletes it once it is old.
        let _ = files.remove_file(&path);
    }
}

/// Whether the run `run_id` holds its journal lock now, tested without creating the lock
/// file (MG-REQ-1316.2).
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the lock file exists but cannot be opened.
pub fn journal_locked(
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
) -> Result<bool, OpsError> {
    let path = settings.journal_lock(run_id);
    match files.lock_existing(&path) {
        Ok(held) => Ok(held.is_none()),
        Err(PortError::NotFound(_)) => Ok(false),
        Err(source) => Err(OpsError::File {
            path: path.display().to_string(),
            source,
        }),
    }
}

/// The lock of the journal at `journal`, beside it: `<run_id>.lock` for `<run_id>.jsonl`.
pub(crate) fn lock_of(journal: &Path) -> PathBuf {
    journal.with_extension("lock")
}

/// Deletes each free lock file of `listed`, the entries of the journal directory, that has no
/// journal and was last modified more than 24 hours before `now` (MG-REQ-1102.6).
pub(crate) fn sweep(files: &dyn FileSystem, listed: &[PathBuf], now: Timestamp) {
    for path in listed {
        if path.extension().is_none_or(|ext| ext != "lock")
            || listed.contains(&path.with_extension("jsonl"))
        {
            continue;
        }
        let old = files
            .entry(path)
            .is_ok_and(|entry| now.unix_nanos() - entry.modified.unix_nanos() > STALE_NANOS);
        if !old {
            continue;
        }
        if let Ok(Some(held)) = files.lock_existing(path) {
            drop(held);
            let _ = files.remove_file(path);
        }
    }
}
