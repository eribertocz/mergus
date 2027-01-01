//! The work zone of a run: its scratch directory, deleted when the run ends (MG-REQ-0503).

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use mergus_ports::{Clock, FileLock, FileSystem, PortError, message};
use mergus_publish::{LEASES, RUNS, forget_leases, is_leased, scratch_dir};

use super::RunError;

/// The lock file of the run `run_id`, beside its scratch directory: a run is alive while it
/// holds it (MG-REQ-0503.3).
fn lock_file(runs: &Path, run_id: &str) -> PathBuf {
    runs.join(format!("{run_id}{LOCK}"))
}

/// The suffix of a run's lock file.
const LOCK: &str = ".lock";

/// Takes the lock of `run_id` under `work` (MG-REQ-0503.3), deletes the scratch directory and
/// the lock file of every run that is not alive, a crash's leftovers, but the lock that proves a
/// lease dead (MG-REQ-0734.4), then creates the
/// scratch directory of `run_id`, readable and writable only by the running user, and
/// returns it with the lock (MG-REQ-0503.1, MG-REQ-1053.2). The directory of a live run is
/// never touched.
pub(crate) fn open_scratch(
    files: &dyn FileSystem,
    work: &Path,
    run_id: &str,
) -> Result<(PathBuf, FileLock), RunError> {
    let mut components = Path::new(run_id).components();
    if !matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(RunError::RunId(run_id.to_owned()));
    }
    let runs = work.join(RUNS);
    let failed = |path: &Path, error: PortError| RunError::scratch(path, &error);
    files
        .create_dir_all(&runs)
        .map_err(|error| failed(&runs, error))?;
    let own = lock_file(&runs, run_id);
    let held = files
        .lock(&own)
        .map_err(|error| failed(&own, error))?
        .ok_or_else(|| failed(&own, PortError::Failed(message!("cycle-already-running"))))?;
    for other in run_ids(files, &runs).map_err(|error| failed(&runs, error))? {
        if other != run_id {
            sweep(files, &runs, &other).map_err(|error| failed(&runs.join(&other), error))?;
        }
    }
    let scratch = scratch_dir(work, run_id);
    files
        .create_private_dir(&scratch)
        .map_err(|error| failed(&scratch, error))?;
    Ok((scratch, held))
}

/// The ids of the runs that left an entry in `runs`: a scratch directory, a lock file, the leases
/// they took, or
/// any other entry, which is deleted as a dead run's.
fn run_ids(files: &dyn FileSystem, runs: &Path) -> Result<BTreeSet<String>, PortError> {
    let entries = match files.list_dir(runs) {
        // No run was ever here.
        Err(PortError::NotFound(_)) => Vec::new(),
        entries => entries?,
    };
    Ok(entries
        .iter()
        .filter(|entry| entry.starts_with(runs) && entry.as_path() != runs)
        .filter_map(|entry| entry.file_name())
        .map(|name| {
            let name = name.to_string_lossy();
            let run_id = name
                .strip_suffix(LOCK)
                .or_else(|| name.strip_suffix(LEASES));
            run_id.unwrap_or(&name).to_owned()
        })
        .collect())
}

/// Deletes the scratch directory and the lock file of the run `run_id` when its lock can be
/// taken: it is not alive (MG-REQ-0503.3). The lock stays while a lease names the run: the next
/// command that takes that lease needs it to prove it dead (MG-REQ-0734.4).
fn sweep(files: &dyn FileSystem, runs: &Path, run_id: &str) -> Result<(), PortError> {
    let lock = lock_file(runs, run_id);
    let Some(held) = files.lock(&lock)? else {
        return Ok(());
    };
    let scratch = runs.join(run_id);
    if files.exists(&scratch)? {
        remove_entry(files, &scratch)?;
    }
    if is_leased(files, runs, run_id)? {
        return Ok(());
    }
    forget_leases(files, runs, run_id)?;
    drop(held);
    remove_lock(files, &lock)
}

/// Whether a run of the work folder `work` other than `run_id` is alive: its lock is held
/// (MG-REQ-0503.3).
///
/// # Errors
///
/// Fails when the locks cannot be read.
pub(crate) fn other_run_alive(
    files: &dyn FileSystem,
    work: &Path,
    run_id: &str,
) -> Result<bool, RunError> {
    let runs = work.join(RUNS);
    let failed = |path: &Path, error: PortError| RunError::scratch(path, &error);
    for other in run_ids(files, &runs).map_err(|error| failed(&runs, error))? {
        let lock = lock_file(&runs, &other);
        if other != run_id
            && files
                .lock(&lock)
                .map_err(|error| failed(&lock, error))?
                .is_none()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// How many times [`runs_ended`] looks, and the pause between two looks.
const LOOKS: u32 = 600;
const PAUSE: Duration = Duration::from_millis(100);

/// Waits for the runs of the work folder `work` to end, up to a minute. Returns whether they did.
///
/// # Errors
///
/// Fails when another run is alive, or the work folder cannot be read.
pub fn runs_ended(
    files: &dyn FileSystem,
    clock: &dyn Clock,
    work: &Path,
) -> Result<bool, RunError> {
    for _ in 0..LOOKS {
        if !other_run_alive(files, work, "")? {
            return Ok(true);
        }
        clock.sleep(PAUSE);
    }
    Ok(false)
}

/// Releases `held`, the lock of the run `run_id`, and deletes its lock file (MG-REQ-0503.3) and
/// what it said of its leases.
pub(crate) fn release(
    files: &dyn FileSystem,
    work: &Path,
    run_id: &str,
    held: FileLock,
) -> Result<(), RunError> {
    let runs = work.join(RUNS);
    let lock = lock_file(&runs, run_id);
    let forgotten = forget_leases(files, &runs, run_id);
    drop(held);
    remove_lock(files, &lock)
        .and(forgotten)
        .map_err(|error| RunError::scratch(&lock, &error))
}

/// Deletes the lock file `lock`, which another run may have deleted already.
fn remove_lock(files: &dyn FileSystem, lock: &Path) -> Result<(), PortError> {
    match files.remove_file(lock) {
        Err(PortError::NotFound(_)) => Ok(()),
        removed => removed,
    }
}

/// Deletes the scratch directory `scratch`, if it is still there.
pub(crate) fn remove_scratch(files: &dyn FileSystem, scratch: &Path) -> Result<(), RunError> {
    let failed = |error: PortError| RunError::scratch(scratch, &error);
    if files.exists(scratch).map_err(failed)? {
        files.remove_dir_all(scratch).map_err(failed)?;
    }
    Ok(())
}

/// Removes `entry`: a directory with everything in it when the port can list it, a file
/// otherwise, since the port has no other way to tell them apart.
pub(crate) fn remove_entry(files: &dyn FileSystem, entry: &Path) -> Result<(), PortError> {
    if files.list_dir(entry).is_ok() {
        files.remove_dir_all(entry)
    } else {
        files.remove_file(entry)
    }
}

/// The run lock of a command that moves a pointer without a scratch directory, `promote` and
/// `rollback`: it is alive while it holds it (MG-REQ-0503.3, MG-REQ-0734.1).
pub struct RunLock<'a> {
    files: &'a dyn FileSystem,
    work: PathBuf,
    run_id: String,
    held: Option<FileLock>,
}

impl<'a> RunLock<'a> {
    /// Takes the lock of the run `run_id` of the work folder `work`.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Scratch`] when the lock cannot be created or another holds it.
    pub fn take(files: &'a dyn FileSystem, work: &Path, run_id: &str) -> Result<Self, RunError> {
        let runs = work.join(RUNS);
        let failed = |path: &Path, error: PortError| RunError::scratch(path, &error);
        files
            .create_dir_all(&runs)
            .map_err(|error| failed(&runs, error))?;
        let own = lock_file(&runs, run_id);
        let held = files
            .lock(&own)
            .map_err(|error| failed(&own, error))?
            .ok_or_else(|| failed(&own, PortError::Failed(message!("cycle-already-running"))))?;
        Ok(Self {
            files,
            work: work.to_path_buf(),
            run_id: run_id.to_owned(),
            held: Some(held),
        })
    }

    /// Hands the lock to the finalizer, which releases it after the journal load and the
    /// lease (MG-REQ-1102.6).
    #[must_use]
    pub fn hand_over(mut self) -> super::WorkZone {
        super::WorkZone {
            work: self.work.clone(),
            scratch: None,
            run_id: self.run_id.clone(),
            lock: self.held.take(),
        }
    }

    /// Releases the lock and deletes its file.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Scratch`] when the file cannot be deleted.
    pub fn release(mut self) -> Result<(), RunError> {
        self.held.take().map_or(Ok(()), |held| {
            release(self.files, &self.work, &self.run_id, held)
        })
    }
}

impl Drop for RunLock<'_> {
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            // Nobody is left to report to: a lock file left behind belongs to no live run.
            drop(release(self.files, &self.work, &self.run_id, held));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_ports::{FileSystem, Timestamp};
    use mergus_sim::{ClockFaults, SimClock, SimFileSystem};

    use super::{RunLock, open_scratch, runs_ended};
    use crate::RunError;

    #[test]
    fn a_run_id_is_one_plain_component() {
        let files = SimFileSystem::new();
        let work = Path::new("/p/work");
        for bad in ["", ".", "..", "../x", "a/b", "/abs"] {
            assert_eq!(
                open_scratch(&files, work, bad).map(|(scratch, _)| scratch),
                Err(RunError::RunId(bad.to_owned())),
                "{bad}"
            );
        }
        let (scratch, _held) = open_scratch(&files, work, "0193a").unwrap();
        let expected = work.join("runs").join("0193a");
        assert_eq!(scratch, expected);
    }

    #[test]
    fn mg_req_0503_an_unusable_scratch_directory_is_mg_0508() {
        let files = SimFileSystem::new();
        let work = Path::new("/p/work");
        files.create_dir_all(work).unwrap();
        files.write(&work.join("runs"), b"a file").unwrap();
        let Err(failed) = open_scratch(&files, work, "0193a") else {
            panic!("the scratch directory opened");
        };
        assert_eq!(failed.code(), Some("MG-0508"));
        assert!(failed.to_string().contains("runs`"), "{failed}");
    }

    /// MG-REQ-0503.3: on a computer where no run ever was, none is alive.
    #[test]
    fn mg_req_0503_3_a_folder_without_runs_has_none_alive() {
        let files = SimFileSystem::new();
        let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
        let work = Path::new("/p/work");
        assert_eq!(runs_ended(&files, &clock, work), Ok(true));
    }

    /// MG-REQ-0503: a lock that cannot be deleted is told by the command that releases it.
    #[test]
    fn mg_req_0503_a_lock_that_stays_is_told() {
        let files = SimFileSystem::new();
        let work = Path::new("/p/work");
        let held = RunLock::take(&files, work, "0193a").unwrap();
        held.release().unwrap();
        let lock = work.join("runs/0193a.lock");
        assert!(!files.exists(&lock).unwrap());

        let held = RunLock::take(&files, work, "0193a").unwrap();
        files.remove_file(&lock).unwrap();
        files.create_dir_all(&lock).unwrap();
        let failed = held.release().unwrap_err();
        assert_eq!(failed.code(), Some("MG-0508"));
        // The finalizer that it was handed to says so too.
        files.remove_dir_all(&lock).unwrap();
        let held = RunLock::take(&files, work, "0193a").unwrap();
        files.remove_file(&lock).unwrap();
        files.create_dir_all(&lock).unwrap();
        let failed = held.hand_over().finish(&files);
        let codes: Vec<_> = failed.iter().map(RunError::code).collect();
        assert_eq!(codes, [Some("MG-0508")]);
    }
}
