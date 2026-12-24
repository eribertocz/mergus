//! Two runs of one project at once: a run is alive while it holds its lock, and no other run
//! deletes what it uses (MG-REQ-0503.3, MG-REQ-0707, MG-REQ-0709.1).

use mergus_cycle::Run;
use mergus_ports::{CancelToken, FileLock, FileSystem};
use mergus_publish::CANDIDATES;
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{COUNT, at, end, orders, root, tree};

/// The scratch directories and lock files of the runs.
pub const RUNS: &str = ".mergus/work/runs";

/// A run `run_id` alive in another process: it holds its lock, and its scratch directory
/// holds an incomplete candidate, `half`, as a step half-way through leaves it.
#[cfg(test)]
pub fn live(files: &SimFileSystem, run_id: &str) -> FileLock {
    let half = at(&format!("{RUNS}/{run_id}/candidates/half"));
    files.create_dir_all(&half).unwrap();
    files
        .write(&half.join("result.arrow.tmp"), b"rows")
        .unwrap();
    files
        .lock(&at(&format!("{RUNS}/{run_id}.lock")))
        .unwrap()
        .unwrap()
}

/// What the live run `run_id` has under `.mergus/work/runs/`, sorted.
#[cfg(test)]
pub fn live_entries(run_id: &str) -> Vec<String> {
    let dir = format!("{RUNS}/{run_id}");
    let mut entries = vec![
        dir.clone(),
        format!("{dir}.lock"),
        format!("{dir}/candidates"),
        format!("{dir}/candidates/half"),
        format!("{dir}/candidates/half/result.arrow.tmp"),
    ];
    entries.sort();
    entries
}

/// A run spares the scratch directory and the lock of a live run, at its start and at its
/// end, and deletes those of a run that is not alive; once the live run ends, the next run
/// deletes what it left (MG-REQ-0503.1, MG-REQ-0503.3).
#[cfg(test)]
pub fn work_zone_spares_a_live_run() {
    let files = orders(COUNT);
    files
        .create_dir_all(&at(&format!("{RUNS}/dead/steps")))
        .unwrap();
    files.write(&at(&format!("{RUNS}/dead.lock")), b"").unwrap();
    let held = live(&files, "live");

    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    let mut expected = live_entries("live");
    expected.extend([format!("{RUNS}/run1"), format!("{RUNS}/run1.lock")]);
    expected.sort();
    assert_eq!(tree(&files, &at(RUNS)), expected);
    end(run);
    assert_eq!(tree(&files, &at(RUNS)), live_entries("live"));

    drop(held);
    end(Run::begin(&files, root(), "run2", CancelToken::new()).unwrap());
    assert!(tree(&files, &at(RUNS)).is_empty());
}

/// While another run is alive, its incomplete candidates are kept, and so is a complete
/// candidate no step of the plan names; once no other run is alive, that one is deleted
/// (MG-REQ-0707.1, MG-REQ-0707.2).
#[cfg(test)]
pub fn resume_spares_a_live_run(planned: &mergus_plan::Plan) {
    let files = orders(COUNT);
    let held = live(&files, "live");
    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    assert!(
        tree(&files, &at(RUNS)).contains(&format!("{RUNS}/live/candidates/half/result.arrow.tmp"))
    );
    let unnamed = at(CANDIDATES).join("unnamed");
    files.create_dir_all(&unnamed).unwrap();
    files.write(&unnamed.join("result.arrow"), b"rows").unwrap();
    files.write(&unnamed.join("complete.json"), b"{}").unwrap();
    run.adopt(planned).unwrap();
    assert!(files.exists(&unnamed).unwrap(), "deleted while a run lives");
    drop(held);
    run.adopt(planned).unwrap();
    assert!(!files.exists(&unnamed).unwrap(), "kept with no other run");
    end(run);
}
