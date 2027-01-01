//! The proof that the lease of a run that was killed is dead (MG-REQ-0734.4). It is the lock file
//! of that run, which every command that starts would delete with the rest of what the run left:
//! the run says beside its lock which leases it takes, and the lock stays while one of them still
//! names the run.

use std::path::{Path, PathBuf};

use mergus_catalog::names_run;
use mergus_ports::{FileSystem, PortError};

use crate::RUNS;

/// The suffix of the file that says which leases a run takes, one path in each line.
pub const LEASES: &str = ".lease";

/// The file that says which leases the run `run_id` takes.
fn leases_file(runs: &Path, run_id: &str) -> PathBuf {
    runs.join(format!("{run_id}{LEASES}"))
}

/// Says that the run `run_id` of the work folder `work`, whose lock the command holds, is about to
/// take the lease `lease`.
///
/// # Errors
///
/// Fails with the file that cannot be written, and why.
pub fn say_lease(
    files: &dyn FileSystem,
    work: &Path,
    run_id: &str,
    lease: &Path,
) -> Result<(), (PathBuf, PortError)> {
    let file = leases_file(&work.join(RUNS), run_id);
    let written = read(files, &file).and_then(|mut said| {
        said.push_str(&format!("{}\n", lease.display()));
        files.write(&file, said.as_bytes())
    });
    written.map_err(|error| (file, error))
}

/// What `file` says, nothing when it is not there.
fn read(files: &dyn FileSystem, file: &Path) -> Result<String, PortError> {
    match files.read(file) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(PortError::NotFound(_)) => Ok(String::new()),
        Err(error) => Err(error),
    }
}

/// Whether a lease that the run `run_id`, which is not alive, took still names it. One that cannot
/// be read may.
///
/// # Errors
///
/// Fails when what the run said cannot be read.
pub fn is_leased(files: &dyn FileSystem, runs: &Path, run_id: &str) -> Result<bool, PortError> {
    let said = read(files, &leases_file(runs, run_id))?;
    Ok(said
        .lines()
        .any(|lease| match files.read(Path::new(lease)) {
            Ok(bytes) => names_run(&bytes, run_id),
            Err(PortError::NotFound(_)) => false,
            Err(_) => true,
        }))
}

/// Forgets which leases the run `run_id` took.
///
/// # Errors
///
/// Fails when the file that says them cannot be removed.
pub fn forget_leases(files: &dyn FileSystem, runs: &Path, run_id: &str) -> Result<(), PortError> {
    match files.remove_file(&leases_file(runs, run_id)) {
        Err(PortError::NotFound(_)) => Ok(()),
        removed => removed,
    }
}
