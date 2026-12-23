//! What a command prints: events on standard output with `--json` (MG-REQ-0260, MG-REQ-0261),
//! otherwise errors in the layout of MG-REQ-1322 and, with `--verbose`, stage lines on
//! standard error (MG-REQ-1347). With `--json`, standard error holds only log lines
//! (MG-REQ-1128).

use std::io::Write;

use mergus_contracts::ValidDocument;
use serde_json::Value;

use crate::args::Verbosity;
use crate::commands::Command;
use crate::error::CliError;
use crate::exit;
use crate::layout::render;
use crate::mode::Mode;
use crate::output::{Listener, Message};

/// Standard output and standard error, as a command writes them in one mode.
pub(crate) struct Terminal<'a> {
    json: bool,
    color: bool,
    verbosity: Verbosity,
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
    /// The events a command that prints one document holds back until it ends
    /// (MG-REQ-0261.1), and that document once it has one.
    held: Option<Held>,
}

/// What a command that prints one document held back.
#[derive(Default)]
struct Held {
    /// Every event line, in order.
    events: Vec<String>,
    /// The document printed when the command succeeds.
    document: Option<String>,
    /// Whether nothing held is printed, whatever the exit code (MG-REQ-0748.5).
    silent: bool,
}

impl<'a> Terminal<'a> {
    /// The terminal of a run in `mode`, with colors when `color` is true.
    pub(crate) fn new(
        mode: Mode,
        color: bool,
        verbosity: Verbosity,
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
    ) -> Self {
        Self {
            json: mode == Mode::Events,
            color,
            verbosity,
            stdout,
            stderr,
            held: None,
        }
    }

    /// Prints `event` as one line of standard output, or holds it back when its command
    /// prints one document, until `run_finished` says how it ended.
    fn event(&mut self, event: &Value) -> Result<(), CliError> {
        if event["type"] == "run_started" && holds_events(event) {
            self.held = Some(Held::default());
        }
        let line = format!("{event}\n");
        let Some(held) = self.held.as_mut() else {
            return write(self.stdout, &line);
        };
        held.events.push(line);
        if event["type"] == "run_finished" {
            self.release(event["exit_code"] == exit::SUCCESS)?;
        }
        Ok(())
    }

    /// Prints what was held: the document alone when the command `succeeded` and has one,
    /// otherwise every event held.
    fn release(&mut self, succeeded: bool) -> Result<(), CliError> {
        let Some(held) = self.held.take().filter(|held| !held.silent) else {
            return Ok(());
        };
        match held.document {
            Some(document) if succeeded => write(self.stdout, &document),
            _ => held
                .events
                .iter()
                .try_for_each(|line| write(self.stdout, line)),
        }
    }

    /// Prints `document` alone, as one line of standard output (MG-REQ-1348), once the
    /// command that holds its events back ends with success.
    fn document(&mut self, document: &ValidDocument) -> Result<(), CliError> {
        let line = format!("{}\n", document.value());
        match self.held.as_mut() {
            Some(held) => {
                held.document = Some(line);
                Ok(())
            }
            None => write(self.stdout, &line),
        }
    }

    /// Drops the events held back, for a command that prints none of its own.
    fn silence(&mut self) {
        if self.held.is_some() {
            self.held = Some(Held {
                silent: true,
                ..Held::default()
            });
        }
    }

    /// Hears `message` with `--json`: standard output holds only events and documents
    /// (MG-REQ-0261), standard error only log lines (MG-REQ-1128.4).
    fn program(&mut self, message: &Message<'_>) -> Result<(), CliError> {
        match message {
            Message::Event(event) => self.event(event.value()),
            Message::Log(line) => write(self.stderr, &format!("{line}\n")),
            Message::Document(document) => self.document(document),
            Message::Object(object) => {
                self.silence();
                write(self.stdout, &format!("{object}\n"))
            }
            Message::Relayed(line) => write(self.stdout, &format!("{line}\n")),
            Message::OnlyRelayed => {
                self.silence();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Hears `message` without `--json`: `--quiet` shows only errors and `--verbose` adds a
    /// line per stage (MG-REQ-1347.3).
    fn person(&mut self, message: &Message<'_>) -> Result<(), CliError> {
        let quiet = self.verbosity == Verbosity::Quiet;
        match message {
            Message::Diagnostic(resolved) => write(self.stderr, &render(resolved, self.color)),
            Message::Unexpected(text) | Message::Question(text) => write(self.stderr, text),
            Message::Document(document) => self.document(document),
            Message::Text(text) if !quiet => write(self.stdout, text),
            Message::Note(line) if !quiet => write(self.stderr, &format!("{line}\n")),
            Message::Stage { number, duration } if self.verbosity == Verbosity::Verbose => {
                let line = format!("stage {number}: {} ms\n", duration.as_millis());
                write(self.stderr, &line)
            }
            Message::Relayed(line) => write(self.stdout, &format!("{line}\n")),
            _ => Ok(()),
        }
    }
}

impl Listener for Terminal<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CliError> {
        if self.json {
            self.program(&message)
        } else {
            self.person(&message)
        }
    }
}

/// Whether the command of `run_started` prints one document instead of its events
/// (MG-REQ-0261.1).
fn holds_events(run_started: &Value) -> bool {
    run_started["command"]
        .as_str()
        .and_then(crate::commands::lookup)
        .is_some_and(Command::holds_events)
}

fn write(out: &mut dyn Write, text: &str) -> Result<(), CliError> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|error| CliError::Internal(format!("the output cannot be written: {error}")))
}
