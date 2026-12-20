//! What a command hands its finalizer once its report is written: its scratch directory, if
//! any, and its run lock, removed after the journal load and the lease (MG-REQ-1102.6).

use std::path::{Path, PathBuf};

use mergus_ports::{FileLock, FileSystem};

use super::RunError;
use super::work_zone::{release, remove_scratch};

/// The scratch directory and the run lock of a command, for its finalizer.
pub struct WorkZone {
    pub(super) root: PathBuf,
    pub(super) scratch: Option<PathBuf>,
    pub(super) run_id: String,
    pub(super) lock: Option<FileLock>,
}

impl std::fmt::Debug for WorkZone {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkZone")
            .field("root", &self.root)
            .field("scratch", &self.scratch)
            .field("run_id", &self.run_id)
            .finish_non_exhaustive()
    }
}

impl WorkZone {
    /// Deletes the scratch directory, then releases the run lock and deletes its file
    /// (MG-REQ-0503.1, MG-REQ-0709.1); returns what failed, each naming the path left behind.
    pub fn finish(mut self, files: &dyn FileSystem) -> Vec<RunError> {
        let Some(lock) = self.lock.take() else {
            return Vec::new();
        };
        let removed = self
            .scratch
            .as_deref()
            .map(|scratch| remove_scratch(files, &self.root, scratch));
        let released = release(files, &self.root, &self.run_id, lock);
        [removed.and_then(Result::err), released.err()]
            .into_iter()
            .flatten()
            .collect()
    }

    /// The project root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}
