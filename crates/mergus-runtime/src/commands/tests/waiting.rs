//! What a command does while another process holds the environments of Python (MG-REQ-0681), and
//! when its operations cannot be opened.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, FileLock, FileSystem as _,
    MonotonicTime, PortError, Timestamp,
};
use mergus_sim::{SimEnvironment, SimPythonInstaller};

use super::{ROOT, environment, on_a_project, operations, project};
use crate::commands::ports::Ports;
use crate::commands::python::ready;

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
    let files = project(&[("code/project.toml", "name = \"sales\"\n")]);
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

/// Operations that cannot be opened.
struct Refused;

impl Database for Refused {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Conflict("operations.sqlite".to_owned()))
    }
}

/// The journal of a run whose operations cannot be opened is kept, with the incident that says why
/// (MG-REQ-0277.2).
#[test]
fn mg_req_0277_2_a_journal_that_is_not_loaded_keeps_its_incident() {
    on_a_project(|machine, call, listener| {
        let ports = crate::Ports {
            environment: &SimEnvironment::new([("MERGUS_ENV", "prod")], None)
                .with_current_dir("/work/shop")
                .with_cache_dir("/home/ana/.cache"),
            ops_database: Some(&Refused),
            ..*machine
        };
        let _ = crate::perform(&ports, call, &["run".to_owned()], listener);
        let settings = operations(Path::new("/work/shop"));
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
