//! MG-REQ-1102.6: the finalizer of a run that publishes deletes its loaded journal, then
//! removes its lease, its scratch directory and its run lock, in that order; a failure of
//! these is printed for a person after `run_finished` (MG-REQ-0709.2).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_ports::{Entry, FileLock, FileSystem, Message, PortError, SeekRead};
use mergus_sim::SimFileSystem;

use super::publish::{lake, publishing, run_on};

/// The simulated file system, recording what is removed, in order; it refuses to remove
/// the lease when `stuck`.
struct Removals<'a> {
    inner: &'a SimFileSystem,
    removed: Mutex<Vec<String>>,
    stuck: bool,
}

impl Removals<'_> {
    fn note(&self, path: &Path) {
        // By components, so that the separators of the host do not matter.
        let parts: Vec<String> = path
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        let has = |name: &str| parts.iter().any(|part| part == name);
        let name = parts.last().cloned().unwrap_or_default();
        let kind = if has("journal") && name.ends_with(".jsonl") {
            "journal"
        } else if name == ".lease" {
            "lease"
        } else if has("runs") && has("work") && name.ends_with(".lock") {
            "run lock"
        } else if has("runs") && has("work") && name.ends_with(".lease") {
            "leases said"
        } else if has("runs") && has("work") {
            "scratch"
        } else {
            return;
        };
        self.removed.lock().unwrap().push(kind.to_owned());
    }
}

impl FileSystem for Removals<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn std::io::Write + Send>, PortError> {
        self.inner.create(path)
    }

    fn sync_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.sync_file(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write_new(path, contents)
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner.lock(path)
    }

    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.inner.lock_existing(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        if self.stuck && path.ends_with(".lease") {
            return Err(PortError::Failed(Message::said(
                "simulated removal failure",
            )));
        }
        let removed = self.inner.remove_file(path);
        if removed.is_ok() {
            self.note(path);
        }
        removed
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let removed = self.inner.remove_dir_all(path);
        if removed.is_ok() {
            self.note(path);
        }
        removed
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename(from, to)
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.inner.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_private_dir(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, PortError> {
        self.inner.canonicalize(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.inner.entry(path)
    }
}

#[test]
fn mg_req_1102_finalizer_removes_in_order() {
    let Some((gold, database)) = lake("finalizer") else {
        return;
    };
    let files = publishing(&gold);
    let removals = Removals {
        inner: &files,
        removed: Mutex::new(Vec::new()),
        stuck: false,
    };
    let ran = run_on(&removals, &database, 5, &["run"]);
    assert_eq!(ran.exit, 0, "{}", ran.stderr);
    let removed = removals.removed.lock().unwrap().clone();
    let last: Vec<&str> = removed
        .iter()
        .map(String::as_str)
        .skip_while(|kind| *kind != "journal")
        .collect();
    assert_eq!(
        last,
        ["journal", "lease", "scratch", "leases said", "run lock"],
        "{removed:?}"
    );
}

#[test]
fn mg_req_0709_a_failed_removal_warns_after_run_finished() {
    a_failed_removal_warns(&["run", "--json"]);
    a_failed_removal_warns(&["run"]);
}

fn a_failed_removal_warns(args: &[&str]) {
    let Some((gold, database)) = lake("stuck-lease") else {
        return;
    };
    let json = args.contains(&"--json");
    let files = publishing(&gold);
    let removals = Removals {
        inner: &files,
        removed: Mutex::new(Vec::new()),
        stuck: true,
    };
    let ran = run_on(&removals, &database, 6, args);
    assert_eq!(ran.exit, 0, "{}", ran.stderr);
    // The stream ends with `run_finished`, and holds no event of the failure.
    let last = ran.stdout.lines().last().unwrap_or_default();
    assert_eq!(last.contains("\"run_finished\""), json, "{last}");
    assert!(!ran.stdout.contains("MG-1303"), "{}", ran.stdout);
    // The warning is for a person, naming the lease left behind, or with `--json` a log line
    // (MG-REQ-1128.2); the rest is removed.
    assert!(ran.stderr.contains("MG-1303"), "{}", ran.stderr);
    assert_eq!(ran.stderr.contains(".lease"), !json, "{}", ran.stderr);
    let removed = removals.removed.lock().unwrap().clone();
    assert!(
        removed.ends_with(&["scratch", "leases said", "run lock"].map(str::to_owned)),
        "{removed:?}"
    );
}
