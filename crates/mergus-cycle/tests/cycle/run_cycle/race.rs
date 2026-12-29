//! Two runs complete the same fingerprint: the candidate the first moves among the others
//! survives the second's move (MG-REQ-0503.3, MG-REQ-0709.1).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mergus_cycle::{Executed, Run};
use mergus_ports::{CancelToken, FileLock, FileSystem, PortError, SeekRead};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{
    COUNT, Log, at, cleared, database, end, models, orders, plan, read, work as folder,
};

/// What the other run's `complete.json` holds.
const OTHER: &[u8] = b"{\"run_id\":\"other\"}\n";

/// The simulated file system, where another run moves its complete candidate among the
/// others just after the first run checked that none was there: at the first look at, or
/// move to, a candidate's directory.
#[cfg(test)]
struct Overtaken<'a> {
    inner: &'a SimFileSystem,
    armed: AtomicBool,
    /// Whether the candidate of the other run is complete.
    is_complete: bool,
    target: std::sync::Mutex<Option<PathBuf>>,
}

#[cfg(test)]
impl FileSystem for Overtaken<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn std::io::Write + Send>, PortError> {
        self.inner.create(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename(from, to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.overtake(to)?;
        self.inner.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        if path.parent() == Some(at("work/candidates").as_path()) {
            self.overtake(path)?;
        }
        self.inner.exists(path)
    }
}

#[cfg(test)]
impl Overtaken<'_> {
    /// Once: moves the other run's complete candidate to `to`, with the rows the first run
    /// staged for it.
    fn overtake(&self, to: &Path) -> Result<(), PortError> {
        if !self.armed.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        // The run computes one model at a time, each in a folder of its own.
        let staged = at("work/runs/run1/candidates");
        let staged = self.inner.list_dir(&staged)?.remove(0);
        let rows = self.inner.read(&staged.join("result.arrow"))?;
        self.inner.create_dir_all(to)?;
        self.inner.write(&to.join("result.arrow"), &rows)?;
        if self.is_complete {
            self.inner.write(&to.join("complete.json"), OTHER)?;
        }
        *self.target.lock().unwrap() = Some(to.to_path_buf());
        Ok(())
    }
}

#[test]
fn mg_req_0503_another_runs_candidate_survives_the_move() {
    let files = orders(COUNT);
    let overtaken = Overtaken {
        inner: &files,
        armed: AtomicBool::new(true),
        is_complete: true,
        target: std::sync::Mutex::new(None),
    };
    let database = database();
    let project = read(&files);
    let run = Run::begin(&overtaken, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    let executed = run
        .execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    assert!(
        matches!(executed, Executed::Finished { .. }),
        "{executed:?}"
    );
    let staged = run.scratch().join("candidates");
    assert!(files.list_dir(&staged).unwrap().is_empty(), "ours is kept");
    end(run);

    let target = overtaken.target.lock().unwrap().clone().unwrap();
    assert!(target.starts_with(at("work/candidates")));
    assert_eq!(files.read(&target.join("complete.json")).unwrap(), OTHER);
}

/// MG-REQ-0503.3: a folder in the way that no run completed is no result, and the run says it.
#[test]
fn mg_req_0503_an_incomplete_candidate_is_not_a_result() {
    let files = orders(COUNT);
    let overtaken = Overtaken {
        inner: &files,
        armed: AtomicBool::new(true),
        is_complete: false,
        target: std::sync::Mutex::new(None),
    };
    let database = database();
    let project = read(&files);
    let run = Run::begin(&overtaken, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    let executed = run.execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work);
    let error = executed.unwrap_err();
    assert_eq!(error.code(), Some("MG-0704"), "{error}");
    end(run);
}
