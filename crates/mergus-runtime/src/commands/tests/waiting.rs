//! What a command waits for while another process holds it: the environments of Python
//! (MG-REQ-0681) and the ops database (MG-REQ-1316.3).

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, FileLock, FileSystem as _,
    MonotonicTime, PortError, Timestamp,
};
use mergus_sim::{SimEnvironment, SimPythonInstaller};

use super::{FileOps, ROOT, environment, on_a_project, project};
use crate::commands::ports::Ports;
use crate::commands::python::ready;
use crate::{Argument, Request as _, RunStatusRequest, run_status};

/// The lock of the environments of Python in the cache of [`environment`].
const LOCK: &str = "/home/ana/.cache/mergus/python/.lock";

/// A clock whose first wait ends what another process held.
struct Releasing<'c> {
    clock: &'c dyn Clock,
    held: Mutex<Option<FileLock>>,
}

impl Clock for Releasing<'_> {
    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    fn monotonic(&self) -> MonotonicTime {
        self.clock.monotonic()
    }

    fn sleep(&self, duration: Duration) {
        self.held.lock().unwrap().take();
        self.clock.sleep(duration);
    }
}

/// The error of the Python of a project, while another command holds the lock of the
/// environments until the first wait; `None` when it is ready. The command is `cancelled` or
/// not.
fn while_held(cancelled: bool) -> Option<String> {
    let files = project(&[("project.toml", "name = \"sales\"\n")]);
    files
        .create_dir_all(Path::new(LOCK).parent().unwrap())
        .unwrap();
    let held = files.lock(Path::new(LOCK)).unwrap();
    assert!(held.is_some());
    let mut said = None;
    on_a_project(|machine, call, _| {
        if cancelled {
            call.cancel.cancel();
        }
        let machine = crate::Ports {
            environment: &environment(),
            files: &files,
            clock: &Releasing {
                clock: machine.clock,
                held: Mutex::new(held),
            },
            python: &SimPythonInstaller::new(&files),
            ..*machine
        };
        let ready = ready(&Ports::new(&machine, call), Path::new(ROOT), Vec::new());
        said = ready.err().map(|error| error.to_string());
    });
    said
}

#[test]
fn mg_req_0681_a_command_waits_for_the_one_that_creates_the_environment() {
    assert_eq!(while_held(false), None);
    let cancelled = while_held(true).unwrap();
    let said = "cancelled while another command used the environment";
    assert!(cancelled.contains(said), "{cancelled}");
}

/// An ops database that another process holds for the first `refusals` connections.
struct Held {
    ops: FileOps,
    refusals: usize,
    asked: AtomicUsize,
}

impl Database for Held {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        if self.asked.fetch_add(1, Ordering::Relaxed) < self.refusals {
            return Err(PortError::Conflict("ops.duckdb".to_owned()));
        }
        self.ops.connect(location)
    }
}

/// The code `run status` stops with while another process holds the ops database for the first
/// `refusals` connections, and how many it asks for.
fn status_while_held(refusals: usize) -> (&'static str, usize) {
    let database = Held {
        ops: FileOps::new(),
        refusals,
        asked: AtomicUsize::new(0),
    };
    let mut code = "";
    on_a_project(|machine, call, listener| {
        let settings = mergus_ops::OpsSettings::of_project(Path::new("/work/shop"), None);
        let file = settings.database();
        machine
            .files
            .create_dir_all(file.parent().unwrap())
            .unwrap();
        // The database with its tables is a real file; the ops directory names it.
        mergus_ops::OpsStore::open(&database.ops, machine.files, &settings).unwrap();
        machine.files.write(&file, b"ops").unwrap();
        let ports = crate::Ports {
            ops_database: Some(&database),
            ..*machine
        };
        let run_id = Argument::Positional("0af7651916cd43dd8448eb211c80319c");
        let request = RunStatusRequest::new([run_id]).unwrap();
        let stopped = run_status(&ports, call, &request, listener).unwrap_err();
        code = stopped.0.diagnostics[0].code;
    });
    (code, database.asked.into_inner())
}

#[test]
fn mg_req_1316_3_a_busy_ops_database_is_read_once_more() {
    // The version of the database is asked for before the run, which is then read twice.
    assert_eq!(status_while_held(usize::MAX), ("MG-1319", 3));
    // The other process let it go: the run is unknown.
    assert_eq!(status_while_held(2), ("MG-1316", 3));
}

/// The journal of a run whose ops cannot be opened is kept, with the incident that says why
/// (MG-REQ-0277.2).
#[test]
fn mg_req_0277_2_a_journal_that_is_not_loaded_keeps_its_incident() {
    let database = Held {
        ops: FileOps::new(),
        refusals: usize::MAX,
        asked: AtomicUsize::new(0),
    };
    on_a_project(|machine, call, listener| {
        let ports = crate::Ports {
            environment: &SimEnvironment::new([("MERGUS_ENV", "prod")], None)
                .with_current_dir("/work/shop")
                .with_cache_dir("/home/ana/.cache"),
            ops_database: Some(&database),
            ..*machine
        };
        let _ = crate::perform(&ports, call, &["run".to_owned()], listener);
        let settings = mergus_ops::OpsSettings::of_project(Path::new("/work/shop"), None);
        let kept: Vec<String> = machine
            .files
            .list_dir(&settings.journals())
            .unwrap()
            .iter()
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "jsonl")
            })
            .map(|path| String::from_utf8(machine.files.read(path).unwrap()).unwrap())
            .collect();
        assert_eq!(kept.len(), 1);
        let incident = "\"kind\":\"incident\"}";
        let incidents = kept[0].lines().filter(|line| line.ends_with(incident));
        assert_eq!(incidents.count(), 1, "{}", kept[0]);
    });
}
