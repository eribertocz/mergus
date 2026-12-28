//! The runs a page starts: each a process of its own, as if the person had started it in a
//! terminal, that goes on when the server stops (MG-REQ-1430.4, MG-REQ-1409).

use mergus_contracts::{Text, text};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_ports::{Child, ProcessCommand};
use serde_json::Value;

use super::left_in;
use crate::commands::catalog;
use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::run_id;
use crate::commands::table::{Command, ENV, JSON, PROJECT_FILE};
use crate::commands::trace::TRACEPARENT;
use crate::{Action, ActionRequest, Asking, Problem};

/// How long a run has to say its first event, before the page is told that it did not start. It
/// may first load the journals that other runs left and wait for a busy ops database.
const FIRST_EVENT: Duration = Duration::from_secs(60);

/// The start of the name of the file a run writes its output to.
const OUTPUT: &str = "run-";

/// The exit codes of an internal error (MG-REQ-1128.3).
const INTERNAL: std::ops::RangeInclusive<i64> = 10..=19;

/// The runs that pages started.
pub(super) struct Runs<'a> {
    ports: crate::Ports<'a>,
    root: &'a Path,
    place: &'a Path,
    environment: String,
    going: Vec<Going>,
}

/// A run that goes on.
struct Going {
    child: Box<dyn Child>,
    /// What it writes, on standard output and standard error.
    output: PathBuf,
    /// The page that waits for its `run_id`, and until when.
    waiting: Option<(Asking, Duration)>,
}

impl<'a> Runs<'a> {
    /// The runs of the project at `root`, on the environment of `ports`, whose output goes to
    /// `place`. What the runs of an earlier server wrote there is removed when they ended.
    pub(super) fn new(ports: &Ports<'a>, root: &'a Path, place: &'a Path) -> Self {
        for output in left_in(ports.files, place, OUTPUT) {
            let ended = lines(ports.files, &output)
                .iter()
                .rev()
                .find(|line| line["type"] == "run_finished")
                .and_then(|line| line["exit_code"].as_i64());
            if ended.is_some_and(|code| !INTERNAL.contains(&code)) {
                // One that cannot be removed now is by the next server.
                let _ = ports.files.remove_file(&output);
            }
        }
        Self {
            ports: ports.machine(),
            root,
            place,
            environment: ports.env.to_owned(),
            going: Vec::new(),
        }
    }

    /// Does what `request` asks: starts a process, whose `run_id` answers it later.
    pub(super) fn start(&mut self, request: ActionRequest) {
        let ActionRequest {
            action,
            trace,
            answer,
        } = request;
        let command = match action {
            Action::Run => Command::Run,
        };
        // Another trace, that of this server, would be a lie: an empty one is none.
        let trace = trace.map(|trace| trace.traceparent(self.ports.random.next_u64()));
        match self.spawn(command, trace.unwrap_or_default()) {
            Ok((child, output)) => {
                let until = self.ports.clock.monotonic().elapsed() + FIRST_EVENT;
                self.going.push(Going {
                    child,
                    output,
                    waiting: Some((answer, until)),
                });
            }
            Err(_) => answer(Err(not_started())),
        }
    }

    /// Starts `command` in the project, with the `traceparent` given.
    fn spawn(
        &self,
        command: Command,
        traceparent: String,
    ) -> Result<(Box<dyn Child>, PathBuf), mergus_ports::PortError> {
        let program = self.ports.spawner.current_exe()?;
        let project = self.root.join("project.toml");
        let args = [
            command.name(),
            ENV,
            &self.environment,
            JSON,
            PROJECT_FILE,
            &project.display().to_string(),
        ];
        let command = ProcessCommand {
            program: program.display().to_string(),
            args: args.map(str::to_owned).to_vec(),
            current_dir: Some(self.root.to_path_buf()),
            env: vec![(TRACEPARENT.to_owned(), traceparent)],
            clear_env: false,
        };
        let name = format!("{OUTPUT}{}.jsonl", run_id::draw(self.ports.random));
        let output = self.place.join(name);
        let child = self.ports.spawner.detach(&command, Some(&output))?;
        Ok((child, output))
    }

    /// Answers the pages whose run started or did not, and forgets the runs that ended.
    pub(super) fn look(&mut self) {
        let now = self.ports.clock.monotonic().elapsed();
        let files = self.ports.files;
        self.going.retain_mut(|run| {
            // Asked before the file is read, so that a run that ended has written it whole.
            let ended = run.child.try_wait().ok().flatten();
            if let Some((answer, until)) = run.waiting.take() {
                match started(&lines(files, &run.output)) {
                    Some(answered) => answer(answered),
                    None if ended.is_some() || now >= until => answer(Err(not_started())),
                    None => run.waiting = Some((answer, until)),
                }
            }
            let Some(code) = ended else {
                return true;
            };
            // What a run that failed by itself wrote is kept, to be sent with a report.
            if code.is_some_and(|code| !INTERNAL.contains(&i64::from(code))) {
                let _ = files.remove_file(&run.output);
            }
            false
        });
    }
}

/// The lines of the file at `path` that are JSON.
fn lines(files: &dyn mergus_ports::FileSystem, path: &Path) -> Vec<Value> {
    let bytes = files.read(path).unwrap_or_default();
    bytes
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect()
}

/// What the first events of a run answer: its `run_id`, or the error that stopped it before.
fn started(lines: &[Value]) -> Option<Result<String, Problem>> {
    lines.iter().find_map(|line| match line["type"].as_str()? {
        "run_started" => Some(Ok(line["run_id"].as_str()?.to_owned())),
        "diagnostic" if line["severity"] == "error" => Some(Err(problem(line))),
        _ => None,
    })
}

/// The problem of the event `diagnostic`, which says what the CLI says (MG-REQ-1433.3).
fn problem(diagnostic: &Value) -> Problem {
    let text = |key: &str| diagnostic[key].as_str().unwrap_or_default().to_owned();
    let code = text("code");
    let location = &diagnostic["location"];
    let location = location["file"].as_str().map(|file| {
        let line = location["line"].as_i64();
        line.map_or_else(|| file.to_owned(), |line| format!("{file}:{line}"))
    });
    Problem {
        title: catalog::title(&code).unwrap_or_default(),
        message: text("message"),
        hint: text("hint"),
        location,
        internal: catalog::entry(&code)
            .is_none_or(|entry| INTERNAL.contains(&i64::from(entry.exit_code))),
        code,
    }
}

/// The problem of a run that did not start, for a reason that is not the project's: it holds no
/// detail (MG-REQ-1433.3).
fn not_started() -> Problem {
    let code = CommandError::Internal(Text::verbatim("")).code();
    Problem {
        code: code.to_owned(),
        title: catalog::title(code).unwrap_or_default(),
        message: text!("runtime-did-not-start").to_string(),
        hint: catalog::entry(code)
            .map(|entry| entry.hint)
            .unwrap_or_default(),
        location: None,
        internal: true,
    }
}
