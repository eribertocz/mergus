//! `mergus dev` (MG-REQ-1308) on simulated ports: each look of the command at the files is
//! one step of a script that saves files, and ends with Ctrl-C.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, ThreadId};
use std::time::Duration;

use mergus_ports::real::RealDatabase;
use mergus_ports::{Clock, FileSystem, MonotonicTime, PythonInstaller, Timestamp};
use mergus_runtime::CancelToken;
use mergus_sim::{
    ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimPythonInstaller,
    SimRandom,
};

use super::publish::{FakeMenura, run_on};
use super::{
    CACHE_DIR, NoInput, NoNetwork, OPS_DATABASE, PROJECT, ROOT, SPAWNER, SQL_PARSER, START, Setup,
    project,
};
use crate::args::Invocation;
use crate::commands::Command;
use crate::dev::{Preview, dev};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::Output;
use crate::preview::LastStep;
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
    /// The thread of the command, and whether a preview computes: the only time at which a
    /// step happens in another thread, the one that watches during the preview.
    command: ThreadId,
    computing: &'a AtomicBool,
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
        if self.command == thread::current().id() || self.computing.load(Ordering::SeqCst) {
            self.step();
        } else {
            thread::yield_now();
        }
    }
}

/// A preview that writes down what it was asked, and computes until it is cancelled when the
/// model is `slow`.
#[derive(Default)]
struct Asked {
    asked: RefCell<Vec<String>>,
    computing: AtomicBool,
}

impl Preview for Asked {
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CliError> {
        self.asked.borrow_mut().push(model.to_owned());
        if model == "slow" {
            self.computing.store(true, Ordering::SeqCst);
            while !ports.cancel.is_cancelled() {
                thread::yield_now();
            }
            self.computing.store(false, Ordering::SeqCst);
            self.asked.borrow_mut().push("cancelled".to_owned());
            return Ok(None);
        }
        output.report(&format!("preview of {model}\n"))?;
        Ok(Some(Vec::new()))
    }
}

/// Runs `dev` on `files` while `steps` happen: the previews asked for, standard output and
/// standard error.
fn dev_while(files: &SimFileSystem, steps: &[Step]) -> (Vec<String>, String, String) {
    let asked = Asked::default();
    let (stdout, stderr) = dev_showing(files, steps, &asked, &asked.computing);
    (asked.asked.into_inner(), stdout, stderr)
}

/// Runs `dev` on `files`, with the previews of `preview`, while `steps` happen, those
/// during a preview once it is `computing`: standard output and standard error.
fn dev_showing(
    files: &SimFileSystem,
    steps: &[Step],
    preview: &dyn Preview,
    computing: &AtomicBool,
) -> (String, String) {
    let cancel = CancelToken::new();
    let clock = Script {
        inner: SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default()),
        files,
        cancel: cancel.clone(),
        steps: Mutex::new((steps.to_vec(), 0)),
        command: thread::current().id(),
        computing,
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
    watched(&ports, preview)
}

/// `mergus dev` with `args`.
fn invocation(args: &[&str]) -> Invocation {
    let line = [&["dev"], args].concat();
    let line: Vec<String> = line.into_iter().map(str::to_owned).collect();
    crate::args::parse(&line).unwrap()
}

/// Runs `dev` on `ports`: as [`dev_showing`] returns it.
fn watched(ports: &Ports<'_>, preview: &dyn Preview) -> (String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let invocation = invocation(&[]);
    let mut output = Output::new(
        crate::mode::detect(false, false, ports.environment),
        false,
        (ports.clock, ports.files),
        ports.random,
        &mut stdout,
        &mut stderr,
    );
    dev(ports, &invocation, preview, &mut output).unwrap();
    drop(output);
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
            Step::Delete("models/slow.sql"),
            Step::Interrupt,
        ],
    );
    assert_eq!(asked, ["orders", "added"], "{stdout}{stderr}");
    assert_eq!(
        stdout,
        "2 models: no errors\n2 models: no errors\n2 models: no errors\npreview of orders\n\
         3 models: no errors\npreview of added\n2 models: no errors\n\
         1 model: no errors\n"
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

/// MG-REQ-1308: a saved model shows its rows as `mergus preview` does, what the engine rejects
/// is shown like an error of the project, and nothing is published nor left in scratch.
#[test]
fn mg_req_1308_a_saved_model_shows_its_rows() {
    let files = two_models();
    let (stdout, stderr) = dev_showing(
        &files,
        &[
            Step::Save("models/orders.sql", "SELECT 10 AS id"),
            Step::Save("models/orders.sql", "SELECT CAST('ten' AS INTEGER) AS id"),
            Step::Save("models/orders.sql", "SELECT id + 5 AS id FROM slow"),
            Step::Interrupt,
        ],
        &LastStep::new(&invocation(&[])),
        &AtomicBool::new(false),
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
    assert!(
        made.iter().all(|name| name.starts_with(previews)),
        "{made:?}"
    );
}

/// MG-REQ-0697: `dev` computes with the value of `--param`, also after `project.toml` gives the
/// parameter another one, and says when that value no longer fits.
#[test]
fn mg_req_0697_dev_computes_with_another_value() {
    let files = two_models();
    let asked = invocation(&["--param", "min_id=30"]);
    let (stdout, stderr) = dev_showing(
        &files,
        &[
            Step::Save(
                "project.toml",
                "name = \"sales\"\n[parameters]\nmin_id = 1\n",
            ),
            Step::Save("models/orders.sql", "SELECT $min_id AS id"),
            Step::Save(
                "project.toml",
                "name = \"sales\"\n[parameters]\nmin_id = \"a\"\n",
            ),
            Step::Save("models/orders.sql", "SELECT $min_id AS other"),
            Step::Interrupt,
        ],
        &LastStep::new(&asked),
        &AtomicBool::new(false),
    );
    assert_eq!(stdout.matches("\n30\n").count(), 1, "{stdout}{stderr}");
    assert!(stdout.contains("--param"), "{stdout}");
    assert_eq!(stderr.matches("error[MG-").count(), 1, "{stderr}");
    assert!(stderr.contains("min_id"), "{stderr}");
}

/// MG-REQ-0697.1: `dev` ends at its start when a parameter given is wrong.
#[test]
fn mg_req_0697_1_dev_refuses_a_wrong_parameter() {
    let toml = "name = \"sales\"\n[parameters]\nmin_id = 1\n";
    let files = project(&[
        ("project.toml", toml),
        ("models/orders.sql", "SELECT 1 AS id"),
    ]);
    for (given, code) in [
        ("min_id", "MG-1301"),
        ("other=1", "MG-06"),
        ("min_id=\"a\"", "MG-06"),
    ] {
        let database = RealDatabase::new(Path::new(""));
        let outcome = run_on(&files, &database, 7, &["dev", "--param", given]);
        assert_eq!(outcome.exit, 1, "{given}: {outcome:?}");
        assert!(
            outcome.stderr.contains(&format!("error[{code}")),
            "{outcome:?}"
        );
    }
}

/// MG-REQ-1541.2: the command opens the raw of its environment, so it checks the state version;
/// a command that only reads the files of the project does not.
#[test]
fn mg_req_1541_2_dev_checks_the_state_version() {
    assert!(Command::Dev.needs_state());
    assert!(!Command::Validate.needs_state());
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

/// The file an editor keeps beside an open one is no save.
#[test]
fn mg_req_1308_a_hidden_file_is_no_save() {
    let steps = [Step::Save("models/.orders.swp", "open"), Step::Interrupt];
    let (_, stdout, stderr) = dev_while(&two_models(), &steps);
    assert_eq!(
        (stdout.as_str(), stderr.as_str()),
        ("2 models: no errors\n", "")
    );
}

/// MG-REQ-1308: stage 4 is checked too: a gate that blocks a run blocks here.
#[test]
fn mg_req_1308_a_blocking_gate_is_shown() {
    let model = "models/gold/sales/orders.sql";
    let files = project(&[
        ("project.toml", PROJECT),
        (
            "sources/erp.toml",
            "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
             [pii]\n\"orders.email\" = { allow = true, reason = \"seen\" }\n",
        ),
        (model, "SELECT 1 AS id"),
    ]);
    let saved = Step::Save(model, "SELECT email FROM raw.erp__orders");
    let (asked, stdout, stderr) = dev_while(&files, &[saved, Step::Interrupt]);
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(stdout, "1 model: no errors\n");
    assert_eq!(stderr.matches("error[MG-1010]").count(), 1, "{stderr}");
}
