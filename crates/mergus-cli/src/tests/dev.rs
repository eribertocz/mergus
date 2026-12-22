//! `mergus dev` (MG-REQ-1308) on simulated ports: each look of the command at the files is
//! one step of a script that saves files, and ends with Ctrl-C.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use mergus_ports::real::RealDatabase;
use mergus_ports::{Clock, FileSystem, MonotonicTime, PythonInstaller, Timestamp};
use mergus_runtime::CancelToken;
use mergus_sim::{
    ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimPythonInstaller,
    SimRandom,
};

use super::publish::FakeMenura;
use super::{
    CACHE_DIR, NoInput, NoNetwork, OPS_DATABASE, PROJECT, ROOT, SPAWNER, SQL_PARSER, START, project,
};
use crate::dev::{Preview, dev};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::Output;
use crate::run::Ports;

/// One step of a script: a file to save, or Ctrl-C.
#[derive(Clone, Copy)]
enum Step {
    Save(&'static str, &'static str),
    Delete(&'static str),
    Interrupt,
}

/// A clock whose every sleep makes the next step of a script happen, and adds up the time
/// slept since the last save.
struct Script<'a> {
    inner: SimClock,
    files: &'a SimFileSystem,
    cancel: CancelToken,
    steps: Mutex<(Vec<Step>, i128)>,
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
            Step::Delete(path) => self.files.remove_file(&Path::new(ROOT).join(path)).unwrap(),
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
        self.step();
    }
}

/// A preview that writes down what it was asked, and computes until it is cancelled when the
/// model is `slow`.
#[derive(Default)]
struct Asked(RefCell<Vec<String>>);

impl Preview for Asked {
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CliError> {
        self.0.borrow_mut().push(model.to_owned());
        if model == "slow" {
            while !ports.cancel.is_cancelled() {
                std::thread::yield_now();
            }
            self.0.borrow_mut().push("cancelled".to_owned());
            return Ok(None);
        }
        output.report(&format!("preview of {model}\n"))?;
        Ok(Some(Vec::new()))
    }
}

/// Runs `dev` on `files` while `steps` happen: the previews asked for, standard output and
/// standard error.
fn dev_while(files: &SimFileSystem, steps: &[Step]) -> (Vec<String>, String, String) {
    let cancel = CancelToken::new();
    let clock = Script {
        inner: SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default()),
        files,
        cancel: cancel.clone(),
        steps: Mutex::new((steps.to_vec(), 0)),
    };
    let environment = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None)
        .with_current_dir(ROOT)
        .with_cache_dir(CACHE_DIR);
    let random = SimRandom::new(7);
    let keychain = SimKeychain::new();
    let python = SimPythonInstaller::new(files);
    let database = RealDatabase::new(Path::new(""));
    let ports = Ports {
        environment: &environment,
        files,
        clock: &clock,
        random: &random,
        sql_parser: &*SQL_PARSER,
        terminal: false,
        input: None,
        confirmations: None,
        stderr_terminal: false,
        secret_input: &NoInput,
        keychain: &keychain,
        database: Some(&database),
        cancel,
        cancel_again: CancelToken::new(),
        spawner: &*SPAWNER,
        python: &python as &dyn PythonInstaller,
        process: &FakeMenura,
        witness: None,
        ops_database: Some(&*OPS_DATABASE),
        network: &NoNetwork,
        env: mergus_project::PROD,
    };
    watched(&ports)
}

/// Runs `dev` on `ports`: as [`dev_while`] returns it.
fn watched(ports: &Ports<'_>) -> (Vec<String>, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let asked = Asked::default();
    let invocation = crate::args::parse(&["plan".to_owned()]).unwrap();
    let mut output = Output::new(
        crate::mode::detect(false, false, ports.environment),
        false,
        (ports.clock, ports.files),
        ports.random,
        &mut stdout,
        &mut stderr,
    );
    dev(ports, &invocation, &asked, &mut output).unwrap();
    drop(output);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (asked.0.into_inner(), text(stdout), text(stderr))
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

#[test]
fn mg_req_1308_dev_revalidates_and_never_publishes() {
    let files = two_models();
    let (asked, stdout, stderr) = dev_while(
        &files,
        &[
            // Nothing to show: a file that is no model, then an error.
            Step::Save("notes.txt", "not of the project"),
            Step::Save("project.toml", "name = \"sales\"\n# saved\n"),
            Step::Save("models/orders.sql", "SELEC 1 AS id"),
            // The error is gone: the model saved is shown.
            Step::Save("models/orders.sql", "SELECT 10 AS id"),
            Step::Save("models/added.sql", "SELECT id FROM orders"),
            Step::Delete("models/added.sql"),
            Step::Interrupt,
        ],
    );
    assert_eq!(asked, ["orders", "added"], "{stdout}{stderr}");
    assert_eq!(
        stdout,
        "2 models: no errors\n2 models: no errors\n2 models: no errors\npreview of orders\n\
         3 models: no errors\npreview of added\n2 models: no errors\n"
    );
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
    assert!(stderr.contains("models/orders.sql"), "{stderr}");
    // It never publishes, loads nothing and leaves nothing.
    let mut left = Vec::new();
    everything(&files, Path::new(ROOT), &mut left);
    let names: Vec<&str> = left.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "/work/sales/models/orders.sql",
            "/work/sales/models/slow.sql",
            "/work/sales/notes.txt",
            "/work/sales/project.toml",
        ]
    );
}

/// MG-REQ-1308.2: Ctrl-C cancels the preview under way and ends the command.
#[test]
fn mg_req_1308_2_ctrl_c_cancels_the_preview() {
    let files = two_models();
    let (asked, stdout, stderr) = dev_while(
        &files,
        &[
            Step::Save("models/slow.sql", "SELECT 20 AS id"),
            Step::Interrupt,
        ],
    );
    assert_eq!(asked, ["slow", "cancelled"], "{stdout}{stderr}");
    assert_eq!(stderr, "");
}

/// A save during a preview is checked at once: the preview is cancelled, and refreshed after
/// it with what was saved.
#[test]
fn mg_req_1308_a_save_during_a_preview_is_checked_at_once() {
    let files = two_models();
    let (asked, stdout, stderr) = dev_while(
        &files,
        &[
            Step::Save("models/slow.sql", "SELECT 20 AS id"),
            Step::Save("models/orders.sql", "SELECT 10 AS id"),
            Step::Interrupt,
        ],
    );
    assert_eq!(
        asked,
        ["slow", "cancelled", "orders", "slow", "cancelled"],
        "{stdout}{stderr}"
    );
}

/// An environment the project no longer declares is an error like any other.
#[test]
fn mg_req_1308_an_error_keeps_the_command_watching() {
    let files = project(&[("project.toml", "name = 1\n")]);
    let (asked, stdout, stderr) = dev_while(
        &files,
        &[Step::Save("project.toml", PROJECT), Step::Interrupt],
    );
    assert!(asked.is_empty());
    assert_eq!(stdout, "0 models: no errors\n");
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
}
