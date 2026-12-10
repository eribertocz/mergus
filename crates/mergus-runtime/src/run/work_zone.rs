//! The work zone of a run: its scratch directory, deleted when the run ends (MG-REQ-0503).

use std::path::{Component, Path, PathBuf};

use mergus_ports::{FileSystem, PortError};

use super::RunError;

/// The folder of the scratch directories, relative to the project root (MG-REQ-0503.1).
pub const RUNS: &str = ".mergus/work/runs";

/// The scratch directory of the run `run_id` of the project at `root`:
/// `<root>/.mergus/work/runs/<run_id>` (MG-REQ-0503.1). [`crate::Run`] creates it.
#[must_use]
pub fn scratch_dir(root: &Path, run_id: &str) -> PathBuf {
    under(root, RUNS).join(run_id)
}

/// Deletes every entry of `.mergus/work/runs/` under `root`, left by a run that crashed,
/// then creates the scratch directory of `run_id`, readable and writable only by the running
/// user, and returns it (MG-REQ-0503.1, MG-REQ-1053.2).
pub(crate) fn open_scratch(
    files: &dyn FileSystem,
    root: &Path,
    run_id: &str,
) -> Result<PathBuf, RunError> {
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
    for entry in files
        .list_dir(&runs)
        .map_err(|error| failed(&runs, error))?
    {
        if entry.starts_with(&runs) && entry != runs {
            remove_entry(files, &entry).map_err(|error| failed(&entry, error))?;
        }
    }
    let scratch = scratch_dir(root, run_id);
    files
        .create_private_dir(&scratch)
        .map_err(|error| failed(&scratch, error))?;
    Ok(scratch)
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
                open_scratch(&files, root, bad),
                Err(RunError::RunId(bad.to_owned())),
                "{bad}"
            );
        }
        let scratch = open_scratch(&files, root, "0193a").unwrap();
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
        let failed = open_scratch(&files, root, "0193a").unwrap_err();
        assert_eq!(failed.code(), Some("MG-0508"));
        assert!(
            failed.to_string().contains("`.mergus/work/runs`"),
            "{failed}"
        );
    }
}
