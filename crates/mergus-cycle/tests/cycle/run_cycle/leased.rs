//! The lock of a run that was killed proves its lease dead (MG-REQ-0734.4), so it stays while the
//! lease names the run, and not after.

use std::path::{Path, PathBuf};

use mergus_catalog::CatalogStore;
use mergus_cycle::{Run, RunLock};
use mergus_ports::{CancelToken, FileSystem, Timestamp};
use mergus_publish::{Held, Taker, acquire, say_lease};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};

use crate::run_cycle::fixture::{at, end, tree, work};
use crate::run_cycle::live::{RUNS, live};

/// The lease of `environment` that the run `run_id` takes, after it says so.
#[cfg(test)]
fn take<'a>(
    files: &'a SimFileSystem,
    clock: &'a SimClock,
    run_id: &str,
    environment: &str,
) -> Held<'a> {
    let catalog = CatalogStore::local(files, Path::new("/store"));
    let lease = catalog.lease_file(environment).unwrap();
    say_lease(files, work(), run_id, &lease).unwrap();
    let taker = Taker {
        run_id: run_id.to_owned(),
        command: "run".to_owned(),
        host: "alpha".to_owned(),
        project: PathBuf::from("/project"),
        work: work().to_path_buf(),
        pid: 7,
    };
    acquire(catalog, (files, &|_| false), clock, environment, taker).unwrap()
}

/// What is under `work/runs/`.
#[cfg(test)]
fn left(files: &SimFileSystem) -> Vec<String> {
    tree(files, &at(RUNS))
}

/// The run `run_id`, which takes the leases of `environments` and is killed: nothing releases what
/// it held.
#[cfg(test)]
fn killed(files: &SimFileSystem, clock: &SimClock, run_id: &str, environments: &[&str]) {
    let held = live(files, run_id);
    for environment in environments {
        std::mem::forget(take(files, clock, run_id, environment));
    }
    drop(held);
}

#[test]
fn mg_req_0734_4_the_lock_of_a_killed_run_stays_while_a_lease_names_it() {
    let files = SimFileSystem::new();
    files.create_dir_all(work()).unwrap();
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    killed(&files, &clock, "dead", &["prod", "dev"]);
    let proof = [format!("{RUNS}/dead.lease"), format!("{RUNS}/dead.lock")];

    // Any command that begins cleans the rest.
    let begin = |run_id| Run::begin(&files, work(), run_id, CancelToken::new()).unwrap();
    end(begin("other"));
    assert_eq!(left(&files), proof);
    // The next one on each environment takes its lease at once: no time passes.
    let before = mergus_ports::Clock::now(&clock);
    take(&files, &clock, "next", "prod").release().unwrap();
    end(begin("other"));
    assert_eq!(left(&files)[..2], proof);
    take(&files, &clock, "next", "dev").release().unwrap();
    assert_eq!(mergus_ports::Clock::now(&clock), before);
    end(begin("other"));
    assert!(left(&files).is_empty(), "{:?}", left(&files));
}

#[test]
fn mg_req_0734_4_a_lease_that_cannot_be_read_may_name_the_run() {
    let files = SimFileSystem::new();
    files.create_dir_all(&at(RUNS)).unwrap();
    files.write(&at(&format!("{RUNS}/dead.lock")), b"").unwrap();
    files.create_dir_all(Path::new("/store/folder")).unwrap();
    say_lease(&files, work(), "dead", Path::new("/store/folder")).unwrap();
    let begin = || Run::begin(&files, work(), "other", CancelToken::new()).unwrap();
    end(begin());
    assert_eq!(left(&files).len(), 2);
    files.remove_dir_all(Path::new("/store/folder")).unwrap();
    end(begin());
    assert!(left(&files).is_empty());
}

#[test]
fn mg_req_0734_4_a_command_that_ends_leaves_nothing_of_its_leases() {
    let files = SimFileSystem::new();
    files.create_dir_all(work()).unwrap();
    let lock = RunLock::take(&files, work(), "moved").unwrap();
    say_lease(&files, work(), "moved", Path::new("/store/.lease")).unwrap();
    assert_eq!(left(&files).len(), 2);
    lock.release().unwrap();
    assert!(left(&files).is_empty());
    // A work zone that cannot be written is told.
    files.remove_dir_all(&at(RUNS)).unwrap();
    files.write(&at(RUNS), b"a file").unwrap();
    let failed = say_lease(&files, work(), "moved", Path::new("/store/.lease")).unwrap_err();
    assert_eq!(failed.0, at(&format!("{RUNS}/moved.lease")));
}
