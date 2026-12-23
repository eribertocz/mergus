//! `mergus dev` (MG-REQ-1308) on simulated ports: each look of the command at the files is
//! one step of a script that saves files, and ends with Ctrl-C.

use std::path::Path;
use std::sync::Mutex;
use std::thread::{self, ThreadId};
use std::time::Duration;

use mergus_ports::real::RealDatabase;
use mergus_ports::{CancelToken, Clock, FileSystem, MonotonicTime, Timestamp};
use mergus_runtime::{Call, Ports};
use mergus_sim::{
    ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimPythonInstaller,
    SimRandom,
};

use super::publish::{FakeMenura, run_on};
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

/// A clock whose every sleep makes the next step of a script happen, and adds up the time
/// slept since the last save.
struct Script<'a> {
    inner: SimClock,
    files: &'a SimFileSystem,
    cancel: CancelToken,
    steps: Mutex<(Vec<Step>, i128)>,
    /// The thread of the command: no step happens in the one that watches during a preview.
    command: ThreadId,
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
        } else {
            thread::yield_now();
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
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    run(&ports, &call, false, (&mut stdout, &mut stderr));
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(stdout), text(stderr))
}

/// A project with two models, one of them published.
fn two_models() -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        ("models/orders.sql", "SELECT 1 AS id"),
        ("models/slow.sql", "SELECT 2 AS id"),
    ])
}

/// Every file under `dir`, with its bytes.
fn everything(files: &SimFileSystem, dir: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    for path in files.list_dir(dir).unwrap() {
        match files.read(&path) {
            Ok(bytes) => found.push((path.display().to_string(), bytes)),
            Err(_) => everything(files, &path, found),
        }
    }
}

/// MG-REQ-1308: a saved model shows its rows as `mergus preview` does, what the engine rejects
/// is shown like an error of the project, and nothing is published nor left in scratch.
#[test]
fn mg_req_1308_a_saved_model_shows_its_rows() {
    let files = two_models();
    let (stdout, stderr) = dev_showing(
        &files,
        &[],
        &[
            Step::Save("models/orders.sql", "SELECT 10 AS id"),
            Step::Save("models/orders.sql", "SELECT CAST('ten' AS INTEGER) AS id"),
            Step::Save("models/orders.sql", "SELECT id + 5 AS id FROM slow"),
            Step::Interrupt,
        ],
    );
    let shown = stdout.matches("model `orders`, step `_step1`: 1 row(s)");
    assert_eq!(shown.count(), 2, "{stdout}{stderr}");
    assert!(stdout.contains("\n10\n"), "{stdout}");
    assert!(stdout.contains("\n7\n"), "{stdout}");
    assert_eq!(stderr.matches("error[MG-0708]").count(), 1, "{stderr}");
    let mut left = Vec::new();
    everything(&files, Path::new(ROOT), &mut left);
    let made = left.iter().map(|(name, _)| name.as_str());
    let made: Vec<&str> = made.filter(|name| name.contains(".mergus")).collect();
    let previews = "/work/sales/.mergus/work/previews/";
    let version = "/work/sales/.mergus/state_version";
    assert!(
        made.iter()
            .all(|name| name.starts_with(previews) || *name == version),
        "{made:?}"
    );
}

/// MG-REQ-0604.3, MG-REQ-0605: a saved model whose result has a type no run carries is refused
/// with the message `validate` gives, before any preview, and a time zone works.
#[test]
fn mg_req_0604_3_dev_refuses_the_types_validate_refuses() {
    const LIST: &str = "SELECT ['a'] AS tags";
    let files = two_models();
    let zoned = "SELECT date_trunc('day', TIMESTAMPTZ '2026-07-01 23:30:00+00') \
                 AT TIME ZONE 'Asia/Tokyo' AS moment";
    let (stdout, stderr) = dev_showing(
        &files,
        &[],
        &[
            Step::Save("models/orders.sql", LIST),
            Step::Save("models/orders.sql", "SELECT to_json(['a']) AS tags"),
            Step::Save("models/orders.sql", zoned),
            Step::Interrupt,
        ],
    );
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
    // The check itself refuses the list: it passes at the start and after the two others.
    assert_eq!(stdout.matches(": no errors").count(), 3, "{stdout}");
    assert!(stdout.contains("[\"a\"]"), "{stdout}");
    assert!(stdout.contains("2026-07-01 09:00:00"), "{stdout}");
    let files = project(&[
        ("project.toml", PROJECT),
        ("models/orders.sql", LIST),
        ("models/slow.sql", "SELECT 2 AS id"),
    ]);
    let database = RealDatabase::new(Path::new(""));
    let validated = run_on(&files, &database, 7, &["validate"]);
    assert_eq!(validated.exit, 1, "{validated:?}");
    assert!(
        validated.stderr.starts_with("error[MG-0657]"),
        "{validated:?}"
    );
    let file = "\n  --> models/orders.sql\n";
    assert!(validated.stderr.contains(file), "{validated:?}");
    assert_eq!(stderr, validated.stderr);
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
