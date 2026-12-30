//! `mergus dev` (MG-REQ-1308) on simulated ports: each look of the command at the files is
//! one step of a script that saves files, and ends with Ctrl-C.
// size: one harness: a project that is saved while `dev` looks at it

use mergus_contracts::Text;
use std::cell::RefCell;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{self, ThreadId};
use std::time::Duration;

use mergus_ports::{Clock, FileSystem, MonotonicTime, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};

use super::{ROOT, START, environment, on_a_project, project};
use crate::commands::args;
use crate::commands::dev::{command, dev};
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::preview::Refresh;
use crate::commands::table::Command;
use crate::{Call, CancelToken, CommandError, Diagnostic, Listener, Message, Outcome, Transcript};

/// A valid `code/project.toml`.
const PROJECT: &str = "name = \"sales\"\n";

/// One step of a script: a file to save, or Ctrl-C.
#[derive(Clone, Copy)]
enum Step {
    Save(&'static str, &'static str),
    Delete(&'static str),
    Interrupt,
}

/// How many times a thread waits for what does not come before the test ends without it.
const PATIENCE: u32 = 1_000_000;
/// The most bytes `dev` says in a test: a loop without end stops there, with an error.
const SAID: usize = 1 << 12;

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
        } else if self.waited.fetch_add(1, Ordering::SeqCst) < PATIENCE {
            thread::yield_now();
        } else {
            self.cancel.cancel();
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

impl Refresh for Asked {
    fn refresh(
        &self,
        ports: &Ports<'_>,
        model: &str,
        output: &mut Output<'_>,
    ) -> Result<Option<Vec<Diagnostic>>, CommandError> {
        self.asked.borrow_mut().push(model.to_owned());
        if model == "intermediate.slow" {
            self.computing.store(true, Ordering::SeqCst);
            let turns = (0..PATIENCE * 10).take_while(|_| !ports.cancel.is_cancelled());
            turns.for_each(|_| thread::yield_now());
            self.computing.store(false, Ordering::SeqCst);
            // A panic here would leave the thread that watches without its end.
            let ended = ports.cancel.is_cancelled().then(|| "cancelled".to_owned());
            self.asked.borrow_mut().extend(ended);
            return Ok(None);
        }
        output.progress(&Text::verbatim(format!("preview of {model}")))?;
        Ok(Some(Vec::new()))
    }
}

/// Runs `dev` on `files` while `steps` happen: the previews asked for, standard output and
/// standard error.
fn dev_while(files: &SimFileSystem, steps: &[Step]) -> (Vec<String>, String, String) {
    let asked = Asked::default();
    let (stdout, stderr) = dev_showing(files, steps, Some(&asked), &asked.computing);
    (asked.asked.into_inner(), stdout, stderr)
}

/// Runs `dev` on `files`, with the previews of `preview` or else its own, while `steps` happen, those
/// during a preview once it is `computing`: standard output and standard error.
fn dev_showing(
    files: &SimFileSystem,
    steps: &[Step],
    preview: Option<&dyn Refresh>,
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
        waited: AtomicU32::new(0),
    };
    let mut lines = Lines::default();
    on_a_project(|machine, _, _| {
        let machine = crate::Ports {
            environment: &environment(),
            files,
            clock: &clock,
            ..*machine
        };
        let call = Call {
            cancel,
            ..Call::default()
        };
        let ports = Ports::new(&machine, &call);
        let invocation = args::parse(&["dev".to_owned()]).unwrap();
        let of_output = (ports.clock, ports.files);
        let mut output = Output::new(Box::new(&mut lines), false, of_output, ports.random);
        match preview {
            Some(preview) => dev(&ports, &invocation, preview, &mut output).unwrap(),
            None => assert_eq!(command(&ports, &invocation, &mut output).unwrap(), []),
        }
    });
    (lines.stdout, lines.stderr)
}

/// What `dev` says, as lines: each error with its code and its file.
#[derive(Default)]
struct Lines {
    stdout: String,
    stderr: String,
}

impl Listener for Lines {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        match message {
            Message::Progress(line) => self.stdout.push_str(&format!("{line}\n")),
            Message::Outcome(Outcome::Result(result)) => {
                let shown = result.preview.as_ref().unwrap();
                self.stdout
                    .push_str(&format!("rows: {:?}\n", shown.untrusted_rows));
            }
            Message::Diagnostic(resolved) => {
                let Diagnostic { code, location, .. } = resolved.diagnostic;
                let file = location.as_ref().map(|it| it.file.as_str());
                let line = format!("error[{code}] {}\n", file.unwrap_or_default());
                self.stderr.push_str(&line);
            }
            _ => {}
        }
        if self.stdout.len() + self.stderr.len() > SAID {
            return Err(CommandError::Internal(Text::verbatim("`dev` has no end")));
        }
        Ok(())
    }

    fn transcript(&mut self) -> Transcript {
        Transcript::default()
    }

    fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
        Ok(())
    }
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

/// The declaration of a model that reads that of [`two_models`].
const ADDED: &str = "pauta: 1\nname: intermediate.added\ninputs: {orders: intermediate.orders}\n\
                     code: {duckdb: added.sql}\ncolumns: {id: int32}\n";

// size: one session of `dev`, save by save
#[test]
fn mg_req_1308_dev_revalidates_and_never_publishes() {
    let files = two_models();
    let (asked, stdout, stderr) = dev_while(
        &files,
        &[
            // Nothing to show: a file that is no model, then an error.
            Step::Save("notes.txt", "not of the project"),
            Step::Save("code/project.toml", "name = \"sales\"\n# saved\n"),
            Step::Save("code/models/orders.sql", "SELEC 1 AS id"),
            // The error is gone: the model saved is shown.
            Step::Save("code/models/orders.sql", "SELECT 10 AS id"),
            // A model and its declaration, saved one after the other, and gone.
            Step::Save("code/models/added.model.yaml", ADDED),
            Step::Save("code/models/added.sql", "SELECT id FROM orders"),
            Step::Delete("code/models/added.model.yaml"),
            Step::Delete("code/models/added.sql"),
            Step::Interrupt,
        ],
    );
    assert_eq!(
        asked,
        ["intermediate.orders", "intermediate.added"],
        "{stdout}{stderr}"
    );
    assert_eq!(
        stdout,
        "2 models: no errors\n2 models: no errors\n2 models: no errors\npreview of \
         intermediate.orders\n3 models: no errors\npreview of intermediate.added\n2 models: no errors\n"
    );
    // The declaration came before its code, and went before it.
    let codes = ["error[MG-0658]", "error[MG-0662]"];
    let told = codes.map(|code| stderr.matches(code).count());
    assert_eq!(
        (stderr.matches("error[").count(), told),
        (3, [1, 1]),
        "{stderr}"
    );
    assert!(stderr.contains("code/models/orders.sql"), "{stderr}");
    // It never publishes, loads nothing and leaves nothing.
    let mut left = Vec::new();
    everything(&files, Path::new(ROOT), &mut left);
    let names: Vec<&str> = left.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "/work/sales/code/models/orders.model.yaml",
            "/work/sales/code/models/orders.sql",
            "/work/sales/code/models/slow.model.yaml",
            "/work/sales/code/models/slow.sql",
            "/work/sales/code/project.toml",
            "/work/sales/notes.txt",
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
            Step::Save("code/models/slow.sql", "SELECT 20 AS id"),
            Step::Interrupt,
        ],
    );
    assert_eq!(
        asked,
        ["intermediate.slow", "cancelled"],
        "{stdout}{stderr}"
    );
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
            Step::Save("code/models/slow.sql", "SELECT 20 AS id"),
            Step::Save("code/models/orders.sql", "SELECT 10 AS id"),
            Step::Interrupt,
        ],
    );
    assert_eq!(
        asked,
        [
            "intermediate.slow",
            "cancelled",
            "intermediate.orders",
            "intermediate.slow",
            "cancelled"
        ],
        "{stdout}{stderr}"
    );
}

/// An environment the project no longer declares is an error like any other.
#[test]
fn mg_req_1308_an_error_keeps_the_command_watching() {
    let files = project(&[("code/project.toml", "name = 1\n")]);
    let (asked, stdout, stderr) = dev_while(
        &files,
        &[Step::Save("code/project.toml", PROJECT), Step::Interrupt],
    );
    assert!(asked.is_empty());
    assert_eq!(stdout, "0 models: no errors\n");
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
}

/// MG-REQ-1541.2: the command opens the raw of its environment, so it checks the state version;
/// a command that only reads the files of the project does not.
#[test]
fn mg_req_1541_2_dev_checks_the_state_version() {
    assert!(Command::Dev.needs_state());
    assert!(!Command::Validate.needs_state());
}

/// The file an editor keeps beside an open one is no save.
#[test]
fn mg_req_1308_a_hidden_file_is_no_save() {
    let steps = [
        Step::Save("code/models/.orders.swp", "open"),
        Step::Interrupt,
    ];
    let (_, stdout, stderr) = dev_while(&two_models(), &steps);
    assert_eq!(
        (stdout.as_str(), stderr.as_str()),
        ("2 models: no errors\n", "")
    );
}

/// MG-REQ-1308: stage 4 is checked too: a gate that blocks a run blocks here.
#[test]
fn mg_req_1308_a_blocking_gate_is_shown() {
    let model = "code/models/gold/sales/orders.sql";
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
             [pii]\n\"orders.email\" = { allow = true, reason = \"seen\" }\n",
        ),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\n\
             columns: {id: int64, email: {type: string, personal_data: true}}\n",
        ),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ninputs: {orders: raw.orders}\n\
             code: {duckdb: orders.sql}\ncolumns: {mail: string}\n",
        ),
        (model, "SELECT 'x' AS mail FROM orders"),
    ]);
    let saved = Step::Save(model, "SELECT email AS mail FROM orders");
    let (asked, stdout, stderr) = dev_while(&files, &[saved, Step::Interrupt]);
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(stdout, "1 model: no errors\n");
    assert_eq!(stderr.matches("error[MG-1010]").count(), 1, "{stderr}");
}

/// The last step of each saved model is shown, or why it cannot be.
#[test]
fn mg_req_1308_the_last_step_of_a_saved_model_is_shown() {
    let steps = [
        Step::Save("code/models/orders.sql", "SELECT 10 AS id"),
        Step::Save("code/models/orders.sql", "SELECT error('no orders') AS id"),
        Step::Interrupt,
    ];
    let (stdout, stderr) = dev_showing(&two_models(), &steps, None, &AtomicBool::default());
    assert_eq!(stdout.matches("rows: ").count(), 1, "{stdout}");
    assert!(stdout.contains("10"), "{stdout}");
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
}
