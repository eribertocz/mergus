//! Where a run keeps its work, in the work folder of its project (MG-REQ-0540): the run cycle
//! writes there, stage 6 reads the candidates (MG-REQ-0705) and the lease finds the lock of a run
//! (MG-REQ-0734.4).

use std::path::{Path, PathBuf};

/// The folder of the scratch directories, in the work folder (MG-REQ-0503.1).
pub const RUNS: &str = "runs";

/// The folder of the candidates, in the work folder (MG-REQ-0705.1).
pub const CANDIDATES: &str = "candidates";

/// The rows of a candidate, as an Arrow IPC file.
pub const RESULT: &str = "result.arrow";

/// The scratch directory of the run `run_id` in the work folder `work`: `<work>/runs/<run_id>`
/// (MG-REQ-0503.1). The run cycle creates it.
#[must_use]
pub fn scratch_dir(work: &Path, run_id: &str) -> PathBuf {
    work.join(RUNS).join(run_id)
}
