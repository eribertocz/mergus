//! `mergus dev` (MG-REQ-1308) on simulated ports: each look of the command at the files is
//! one step of a script that saves files, and ends with Ctrl-C.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{self, ThreadId};
use std::time::Duration;

use mergus_ports::real::RealDatabase;
use mergus_ports::{CancelToken, Clock, FileSystem, MonotonicTime, Timestamp};
use mergus_runtime::{Call, Ports};
use mergus_sim::{
    ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimPythonInstaller,
    SimRandom,
};

use super::publish::FakeMenura;
use super::{
    CACHE_DIR, NoNetwork, OPS_DATABASE, PROJECT, ROOT, SPAWNER, SQL_PARSER, START, Setup, project,
};
use crate::run::run;

mod parameters;

/// One step of a script: a file to save, or Ctrl-C.
#[derive(Clone, Copy)]
enum Step {
    Save(&'static str, &'static str),
    Interrupt,
}

/// How many times a thread waits for what does not come before the test ends without it.
const PATIENCE: u32 = 1_000_000;
/// The most bytes `dev` prints in a test: a loop without end stops there, with an error.
const PRINTED: usize = 1 << 12;

/// A clock whose every sleep makes the next step of a script happen, and adds up the time
/// slept since the last save.
struct Script<'a> {
    inner: SimClock,
    files: &'a SimFileSystem,
    cancel: CancelToken,
    steps: Mutex<(Vec<Step>, i128)>,
    /// The thread of the command: no step happens in the one that watches during a preview.
    command: ThreadId,
    /// The sleeps of a thread that watches while no step can happen.
    waited: AtomicU32,
}

impl Script<'_> {
    fn step(&self) {
        let mut state = self.steps.lock().unwrap();
        if state.0.is_empty() {
            // A script that forgets its end does not hang the test.
            self.cancel.cancel();
            return;
        }
        state.1 += 1;
        let at = Timestamp::from_unix_nanos(START + state.1);
        match state.0.remove(0) {
            Step::Save(path, text) => {
                let path = Path::new(ROOT).join(path);
                self.files.write(&path, text.as_bytes()).unwrap();
                self.files.set_modified(&path, at);
            }
            Step::Interrupt => self.cancel.cancel(),
        }
    }
}

impl Clock for Script<'_> {
    fn now(&self) -> Timestamp {
        self.inner.now()
    }
    fn monotonic(&self) -> MonotonicTime {
        self.inner.monotonic()
    }
    fn sleep(&self, duration: Duration) {
        // MG-REQ-1308: a save is seen, and the project checked, within one second.
        assert!(duration <= Duration::from_millis(500), "{duration:?}");
        self.inner.sleep(duration);
        if self.command == thread::current().id() {
            self.step();
        } else if self.waited.fetch_add(1, Ordering::SeqCst) < PATIENCE {
            thread::yield_now();
        } else {
            self.cancel.cancel();
        }
    }
}

/// Runs `mergus dev` with `args` on `files` while `steps` happen: standard output and standard
/// error.
fn dev_showing(files: &SimFileSystem, args: &[&str], steps: &[Step]) -> (String, String) {
    let call = Call::default();
    let clock = Script {
        inner: SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default()),
        files,
        cancel: call.cancel.clone(),
        steps: Mutex::new((steps.to_vec(), 0)),
        command: thread::current().id(),
        waited: AtomicU32::new(0),
    };
    let environment = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None)
        .with_args([&["dev"], args].concat())
        .with_current_dir(ROOT)
        .with_cache_dir(CACHE_DIR);
    let ports = Ports {
        environment: &environment,
        files,
        clock: &clock,
        random: &SimRandom::new(7),
        sql_parser: &*SQL_PARSER,
        keychain: &SimKeychain::new(),
        database: Some(&RealDatabase::new(Path::new(""))),
        spawner: &*SPAWNER,
        python: &SimPythonInstaller::new(files),
        process: &FakeMenura,
        witness: None,
        ops_database: Some(&*OPS_DATABASE),
        network: &NoNetwork,
    };
    let (mut stdout, mut stderr) = ([0; PRINTED], [0; PRINTED]);
    let (mut out, mut err) = (&mut stdout[..], &mut stderr[..]);
    run(&ports, &call, false, (&mut out, &mut err));
    let (out, err) = (PRINTED - out.len(), PRINTED - err.len());
    let text = |bytes: &[u8]| std::str::from_utf8(bytes).unwrap().to_owned();
    (text(&stdout[..out]), text(&stderr[..err]))
}

/// A project with two models, one of them published.
fn two_models() -> SimFileSystem {
    project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id"),
        (
            "code/models/slow.model.yaml",
            "pauta: 1\nname: intermediate.slow\ncode: {duckdb: slow.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/slow.sql", "SELECT 2 AS id"),
    ])
}

/// Every file under `dir`, with its bytes.
fn everything(files: &SimFileSystem, dir: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    for path in files.list_dir(dir).unwrap() {
        match files.read(&path) {
            Ok(bytes) => found.push((path.display().to_string().replace('\\', "/"), bytes)),
            Err(_) => everything(files, &path, found),
        }
    }
}

/// MG-REQ-1308.2: Ctrl-C is how the command ends, so it ends well.
#[test]
fn mg_req_1308_2_the_command_ends_well_with_ctrl_c() {
    let files = two_models();
    let setup = Setup {
        files: &files,
        cwd: ROOT,
        args: &["dev"],
        vars: &[],
        random: &SimRandom::new(7),
        seed: 7,
        terminal: false,
        input: None,
    };
    let outcome = setup.run_cancelled(&*OPS_DATABASE);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(outcome.stderr, "");
}
