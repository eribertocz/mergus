//! The work zone of a run: its scratch directory, deleted when the run ends (MG-REQ-0503).

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use mergus_ports::{FileLock, FileSystem, PortError};

use super::RunError;

/// The folder of the scratch directories, relative to the project root (MG-REQ-0503.1).
pub const RUNS: &str = ".mergus/work/runs";

/// The scratch directory of the run `run_id` of the project at `root`:
/// `<root>/.mergus/work/runs/<run_id>` (MG-REQ-0503.1). [`crate::Run`] creates it.
#[must_use]
pub fn scratch_dir(root: &Path, run_id: &str) -> PathBuf {
    under(root, RUNS).join(run_id)
}

/// The lock file of the run `run_id`, beside its scratch directory: a run is alive while it
/// holds it (MG-REQ-0503.3).
fn lock_file(runs: &Path, run_id: &str) -> PathBuf {
    runs.join(format!("{run_id}{LOCK}"))
}

/// The suffix of a run's lock file.
const LOCK: &str = ".lock";

/// Takes the lock of `run_id` under `root` (MG-REQ-0503.3), deletes the scratch directory and
/// the lock file of every run that is not alive, a crash's leftovers, then creates the
/// scratch directory of `run_id`, readable and writable only by the running user, and
/// returns it with the lock (MG-REQ-0503.1, MG-REQ-1053.2). The directory of a live run is
/// never touched.
pub(crate) fn open_scratch(
    files: &dyn FileSystem,
    root: &Path,
    run_id: &str,
) -> Result<(PathBuf, FileLock), RunError> {
    let mut components = Path::new(run_id).components();
    if !matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(RunError::RunId(run_id.to_owned()));
    }
    let runs = under(root, RUNS);
    let failed = |path: &Path, error: PortError| RunError::scratch(root, path, &error);
    files
        .create_dir_all(&runs)
        .map_err(|error| failed(&runs, error))?;
    let own = lock_file(&runs, run_id);
    let held = files
        .lock(&own)
        .map_err(|error| failed(&own, error))?
        .ok_or_else(|| {
            failed(
                &own,
                PortError::Conflict("the run is already running".into()),
            )
        })?;
    for other in run_ids(files, &runs).map_err(|error| failed(&runs, error))? {
        if other != run_id {
            sweep(files, &runs, &other).map_err(|error| failed(&runs.join(&other), error))?;
        }
    }
    let scratch = scratch_dir(root, run_id);
    files
        .create_private_dir(&scratch)
        .map_err(|error| failed(&scratch, error))?;
    Ok((scratch, held))
}

/// The ids of the runs that left an entry in `runs`: a scratch directory, a lock file, or
/// any other entry, which is deleted as a dead run's.
fn run_ids(files: &dyn FileSystem, runs: &Path) -> Result<BTreeSet<String>, PortError> {
    Ok(files
        .list_dir(runs)?
        .iter()
        .filter(|entry| entry.starts_with(runs) && entry.as_path() != runs)
        .filter_map(|entry| entry.file_name())
        .map(|name| {
            let name = name.to_string_lossy();
            name.strip_suffix(LOCK).unwrap_or(&name).to_owned()
        })
        .collect())
}

/// Deletes the scratch directory and the lock file of the run `run_id` when its lock can be
/// taken: it is not alive (MG-REQ-0503.3).
fn sweep(files: &dyn FileSystem, runs: &Path, run_id: &str) -> Result<(), PortError> {
    let lock = lock_file(runs, run_id);
    let Some(held) = files.lock(&lock)? else {
        return Ok(());
    };
    let scratch = runs.join(run_id);
    if files.exists(&scratch)? {
        remove_entry(files, &scratch)?;
    }
    drop(held);
    remove_lock(files, &lock)
}

/// Whether a run of the project at `root` other than `run_id` is alive: its lock is held
/// (MG-REQ-0503.3).
pub(crate) fn other_run_alive(
    files: &dyn FileSystem,
    root: &Path,
    run_id: &str,
) -> Result<bool, RunError> {
    let runs = under(root, RUNS);
    let failed = |path: &Path, error: PortError| RunError::scratch(root, path, &error);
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

/// Releases `held`, the lock of the run `run_id`, and deletes its lock file (MG-REQ-0503.3).
pub(crate) fn release(
    files: &dyn FileSystem,
    root: &Path,
    run_id: &str,
    held: FileLock,
) -> Result<(), RunError> {
    drop(held);
    let lock = lock_file(&under(root, RUNS), run_id);
    remove_lock(files, &lock).map_err(|error| RunError::scratch(root, &lock, &error))
}

/// Deletes the lock file `lock`, which another run may have deleted already.
fn remove_lock(files: &dyn FileSystem, lock: &Path) -> Result<(), PortError> {
    match files.remove_file(lock) {
        Err(PortError::NotFound(_)) => Ok(()),
        removed => removed,
    }
}

/// `relative`, a path separated by `/`, under `root`, built one component at a time so that
/// every path of the work zone has the separators of the host.
pub(crate) fn under(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// Deletes the scratch directory `scratch`, if it is still there.
pub(crate) fn remove_scratch(
    files: &dyn FileSystem,
    root: &Path,
    scratch: &Path,
) -> Result<(), RunError> {
    let failed = |error: PortError| RunError::scratch(root, scratch, &error);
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
    root: PathBuf,
    run_id: String,
    held: Option<FileLock>,
}

impl<'a> RunLock<'a> {
    /// Takes the lock of the run `run_id` of the project at `root`.
    ///
    /// # Errors
    ///
    /// Fails with [`RunError::Scratch`] when the lock cannot be created or another holds it.
    pub fn take(files: &'a dyn FileSystem, root: &Path, run_id: &str) -> Result<Self, RunError> {
        let runs = under(root, RUNS);
        let failed = |path: &Path, error: PortError| RunError::scratch(root, path, &error);
        files
            .create_dir_all(&runs)
            .map_err(|error| failed(&runs, error))?;
        let own = lock_file(&runs, run_id);
        let held = files
            .lock(&own)
            .map_err(|error| failed(&own, error))?
            .ok_or_else(|| {
                failed(
                    &own,
                    PortError::Conflict("the run is already running".into()),
                )
            })?;
        Ok(Self {
            files,
            root: root.to_path_buf(),
            run_id: run_id.to_owned(),
            held: Some(held),
        })
    }

    /// Hands the lock to the finalizer, which releases it after the journal load and the
    /// lease (MG-REQ-1102.6).
    #[must_use]
    pub fn hand_over(mut self) -> super::WorkZone {
        super::WorkZone {
            root: self.root.clone(),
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
            release(self.files, &self.root, &self.run_id, held)
        })
    }
}

impl Drop for RunLock<'_> {
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            // Nobody is left to report to: a lock file left behind belongs to no live run.
            drop(release(self.files, &self.root, &self.run_id, held));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_ports::FileSystem;
    use mergus_sim::SimFileSystem;

    use super::open_scratch;
    use crate::RunError;

    #[test]
    fn a_run_id_is_one_plain_component() {
        let files = SimFileSystem::new();
        let root = Path::new("/p");
        for bad in ["", ".", "..", "../x", "a/b", "/abs"] {
            assert_eq!(
                open_scratch(&files, root, bad).map(|(scratch, _)| scratch),
                Err(RunError::RunId(bad.to_owned())),
                "{bad}"
            );
        }
        let (scratch, _held) = open_scratch(&files, root, "0193a").unwrap();
        let expected = root.join(".mergus").join("work").join("runs").join("0193a");
        assert_eq!(scratch, expected);
    }

    #[test]
    fn mg_req_0503_an_unusable_scratch_directory_is_mg_0508() {
        let files = SimFileSystem::new();
        let root = Path::new("/p");
        let work = root.join(".mergus").join("work");
        files.create_dir_all(&work).unwrap();
        files.write(&work.join("runs"), b"a file").unwrap();
        let Err(failed) = open_scratch(&files, root, "0193a") else {
            panic!("the scratch directory opened");
        };
        assert_eq!(failed.code(), Some("MG-0508"));
        assert!(
            failed.to_string().contains("`.mergus/work/runs`"),
            "{failed}"
        );
    }
}
