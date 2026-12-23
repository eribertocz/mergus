//! Where a run keeps its work under the project root: the run cycle writes there, stage 6 reads
//! the candidates (MG-REQ-0705) and the lease finds the lock of a run (MG-REQ-0734.4).

use std::path::{Path, PathBuf};

/// The folder of the scratch directories, relative to the project root (MG-REQ-0503.1).
pub const RUNS: &str = ".mergus/work/runs";

/// The folder of the candidates, relative to the project root (MG-REQ-0705.1).
pub const CANDIDATES: &str = ".mergus/work/candidates";

/// The rows of a candidate, as an Arrow IPC file.
pub const RESULT: &str = "result.arrow";

/// The scratch directory of the run `run_id` of the project at `root`:
/// `<root>/.mergus/work/runs/<run_id>` (MG-REQ-0503.1). The run cycle creates it.
#[must_use]
pub fn scratch_dir(root: &Path, run_id: &str) -> PathBuf {
    work_path(root, RUNS).join(run_id)
}

/// `relative`, a path separated by `/`, under `root`, built one component at a time so that
/// every path of the work zone has the separators of the host.
#[must_use]
pub fn work_path(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}
