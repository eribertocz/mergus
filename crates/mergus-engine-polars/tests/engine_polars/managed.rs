//! The managed environment of the Polars steps (MG-REQ-0681, MG-REQ-0683.3).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use mergus_contracts::Told as _;
use mergus_engine_polars::{Managed, PythonError, RemoveError};
use mergus_ports::{
    CancelToken, Clock, FileLock, FileSystem as _, Message, MonotonicTime, PythonInstallError,
    PythonInstaller as _, PythonVersions, Timestamp,
};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimPythonInstaller};

const CACHE: &str = "/cache/mergus";

/// What an environment works with.
struct World<'f> {
    files: &'f SimFileSystem,
    python: SimPythonInstaller<'f>,
    clock: SimClock,
    cancel: CancelToken,
}

impl<'f> World<'f> {
    fn new(files: &'f SimFileSystem) -> Self {
        let start = Timestamp::from_unix_nanos(1_800_000_000_000_000_000);
        Self {
            files,
            python: SimPythonInstaller::new(files),
            clock: SimClock::new(7, start, ClockFaults::default()),
            cancel: CancelToken::new(),
        }
    }

    /// The environment of the version `version` of Mergus.
    fn of<'w>(&'w self, version: &'w str) -> Managed<'w> {
        Managed {
            files: self.files,
            python: &self.python,
            clock: &self.clock,
            cancel: &self.cancel,
            version,
            cache: PathBuf::from(CACHE),
        }
    }

    fn exists(&self, path: &str) -> bool {
        self.files.exists(&Path::new(CACHE).join(path)).unwrap()
    }
}

#[test]
fn mg_req_0681_an_environment_is_created_once_and_removes_the_older_ones() {
    let files = SimFileSystem::new();
    let world = World::new(&files);
    for (path, bytes) in [
        ("python/0.9.0/complete", ""),
        ("python/0.11.0/complete", ""),
        ("python/notes/a.txt", ""),
    ] {
        let path = Path::new(CACHE).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, bytes.as_bytes()).unwrap();
    }
    let managed = world.of("0.10.0");
    assert_eq!(managed.directory(), Path::new(CACHE).join("python/0.10.0"));
    assert_eq!(managed.versions(&[]), None);
    assert!(!managed.is_right(&[]));
    managed.install(&[]).unwrap();
    managed.install(&[]).unwrap();
    assert_eq!(world.python.installs(), [managed.directory()]);
    assert!(world.exists("uv/uv"));
    assert_eq!(managed.versions(&[]), Some(world.python.recorded()));
    // The interpreter holds "3.13.0 2.2.0", and `complete` nothing.
    assert_eq!(managed.size(), 12);
    // An older version goes; a newer one and what is not an environment stay.
    assert!(!world.exists("python/0.9.0"));
    assert!(world.exists("python/0.11.0") && world.exists("python/notes"));

    // Another version of `polars` in it: it is created again.
    let other = PythonVersions {
        polars: "1.0.0".to_owned(),
        ..world.python.recorded()
    };
    world.python.place(&managed.interpreter(), &other).unwrap();
    assert!(!managed.is_right(&[]));
    managed.install(&[]).unwrap();
    assert!(managed.is_right(&[]));

    managed.remove().unwrap();
    assert!(!world.exists("python/0.10.0") && !world.exists("uv"));
    assert_eq!(managed.size(), 0);
    managed.remove().unwrap();
}

/// The clock of a command that waits for the lock of another one, which ends meanwhile.
struct Ending {
    clock: SimClock,
    held: Mutex<Option<FileLock>>,
    waits: Mutex<u32>,
}

impl Clock for Ending {
    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    fn monotonic(&self) -> MonotonicTime {
        self.clock.monotonic()
    }

    fn sleep(&self, _: Duration) {
        *self.waits.lock().unwrap() += 1;
        drop(self.held.lock().unwrap().take());
    }
}

/// A command waits for the environment that another one creates.
#[test]
fn mg_req_0681_an_environment_waits_for_the_command_that_creates_one() {
    let files = SimFileSystem::new();
    let world = World::new(&files);
    files
        .create_dir_all(&Path::new(CACHE).join("python"))
        .unwrap();
    let lock = files.lock(&Path::new(CACHE).join("python/.lock")).unwrap();
    assert!(lock.is_some());
    let clock = Ending {
        clock: SimClock::new(7, world.clock.now(), ClockFaults::default()),
        held: Mutex::new(lock),
        waits: Mutex::new(0),
    };
    let managed = Managed {
        clock: &clock,
        ..world.of("0.10.0")
    };
    managed.install(&[]).unwrap();
    assert!(managed.is_right(&[]));
    assert_eq!(*clock.waits.lock().unwrap(), 1);
}

#[test]
fn mg_req_0681_5_a_failure_leaves_no_environment() {
    let files = SimFileSystem::new();
    let world = World::new(&files);
    let managed = world.of("0.10.0");
    let offline = || PythonInstallError::Failed(Message::said("no network"));
    world.python.fail(offline());
    let error = managed.install(&[]).unwrap_err();
    let expected = PythonError::NotCreated {
        cache: CACHE.to_owned(),
        error: offline(),
    };
    assert_eq!(error, expected);
    assert_eq!(error.code(), "MG-0642");
    assert!(error.text().to_string().contains("no network"), "{error}");
    assert!(!world.exists("python/0.10.0"));

    // Another command holds the lock, and Ctrl-C ends the wait.
    files.create_dir_all(&Path::new(CACHE).join("uv")).unwrap();
    let lock = files.lock(&Path::new(CACHE).join("python/.lock")).unwrap();
    world.cancel.cancel();
    let waited = managed.install(&[]).unwrap_err();
    assert_eq!(waited.code(), "MG-0642");
    assert_eq!(managed.remove(), Err(RemoveError::NotCreated(waited)));
    drop(lock);
    managed.install(&[]).unwrap();
}

#[test]
fn mg_req_0682_each_error_has_its_code() {
    let [interpreter, found, version, recorded] =
        ["/usr/bin/python3", "1.0.0", "0.10.0", "2.2.0"].map(str::to_owned);
    let mismatch = PythonError::Mismatch {
        interpreter: interpreter.clone(),
        found,
        version,
        recorded: recorded.clone(),
    };
    let unusable = PythonError::Unusable {
        interpreter,
        detail: mergus_contracts::Text::verbatim("not found"),
        recorded,
    };
    let absent = PythonError::NotInstalled("absent".to_owned());
    let codes = [&PythonError::NoCache, &absent, &mismatch, &unusable].map(PythonError::code);
    assert_eq!(codes, ["MG-0642", "MG-0642", "MG-0643", "MG-0629"]);
    let told = mismatch.to_string();
    for part in ["/usr/bin/python3", "1.0.0", "0.10.0", "2.2.0"] {
        assert!(told.contains(part), "{told}");
    }
    assert!(unusable.to_string().contains("not found"), "{unusable}");
}
