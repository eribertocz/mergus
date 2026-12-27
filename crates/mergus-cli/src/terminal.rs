//! What a command prints: events on standard output with `--json` (MG-REQ-0260, MG-REQ-0261),
//! otherwise errors in the layout of MG-REQ-1322 and, with `--verbose`, stage lines on
//! standard error (MG-REQ-1347). With `--json`, standard error holds only log lines
//! (MG-REQ-1128).

use std::io::Write;

use mergus_contracts::generated::mergus_ui_v1::MergusUi;
use mergus_contracts::names::BINARY;
use mergus_contracts::{Contract, Language, Text, ValidDocument, text};
use mergus_ports::Environment;
use mergus_runtime::{
    Command, CommandError, Listener, Message, Outcome, Presentation, Transcript, Verbosity,
    language,
};
use serde_json::{Value, json};

use crate::idempotency::Tee;
use crate::layout::render;
use crate::mode::{Mode, colors, detect};

/// How a command shows what it says.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Style {
    /// Events or text.
    pub(crate) mode: Mode,
    /// Whether text has colors.
    pub(crate) color: bool,
    /// How much a person reads (MG-REQ-1347.3).
    pub(crate) verbosity: Verbosity,
    /// Whether a transcript is kept, for the record of an idempotency key (MG-REQ-1313).
    pub(crate) recorded: bool,
    /// The language a person reads (MG-REQ-1319).
    pub(crate) language: Language,
}

impl Style {
    /// The style `words` ask for, standard output being a `terminal` or not, with the variables
    /// of `environment`.
    pub(crate) fn of(words: &[String], terminal: bool, environment: &dyn Environment) -> Self {
        let asked = Presentation::of(words);
        let mode = detect(asked.json, terminal, environment);
        Self {
            mode,
            color: colors(mode, environment),
            verbosity: asked.verbosity,
            recorded: asked.recorded,
            language: language(words, environment),
        }
    }
}

/// Standard output and standard error, as a command writes them in one style.
pub(crate) struct Terminal<'a> {
    style: Style,
    stdout: Tee<'a>,
    stderr: Tee<'a>,
    /// The events a command that prints one document holds back until it ends
    /// (MG-REQ-0261.1), and that document once it has one.
    held: Option<Held>,
    /// The command that runs, once it started.
    command: Option<Command>,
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
    /// The terminal that writes to `stdout` and `stderr` in `style`.
    pub(crate) fn new(style: Style, stdout: &'a mut dyn Write, stderr: &'a mut dyn Write) -> Self {
        Self {
            style,
            stdout: Tee::new(stdout, style.recorded),
            stderr: Tee::new(stderr, style.recorded),
            held: None,
            command: None,
        }
    }

    /// Prints `event` as one line of standard output, or holds it back when its command
    /// prints one document, until `run_finished` says how it ended.
    fn event(&mut self, event: &Value) -> Result<(), CommandError> {
        if event["type"] == "run_started" && self.command.is_some_and(prints_one_document) {
            self.held = Some(Held::default());
        }
        let line = format!("{event}\n");
        let Some(held) = self.held.as_mut() else {
            return write(&mut self.stdout, &line);
        };
        held.events.push(line);
        if event["type"] == "run_finished" {
            self.release(event["exit_code"] == 0)?;
        }
        Ok(())
    }

    /// Prints what was held: the document alone when the command `succeeded` and has one,
    /// otherwise every event held.
    fn release(&mut self, succeeded: bool) -> Result<(), CommandError> {
        let Some(held) = self.held.take().filter(|held| !held.silent) else {
            return Ok(());
        };
        match held.document {
            Some(document) if succeeded => write(&mut self.stdout, &document),
            _ => held
                .events
                .iter()
                .try_for_each(|line| write(&mut self.stdout, line)),
        }
    }

    /// Prints `document` alone, as one line of standard output (MG-REQ-1348), once the
    /// command that holds its events back ends with success.
    fn document(&mut self, document: &Value) -> Result<(), CommandError> {
        let line = format!("{document}\n");
        match self.held.as_mut() {
            Some(held) => {
                held.document = Some(line);
                Ok(())
            }
            None => write(&mut self.stdout, &line),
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
    fn program(&mut self, message: &Message<'_>) -> Result<(), CommandError> {
        match message {
            Message::Event(event) => self.event(event.value()),
            Message::Log(line) => write(&mut self.stderr, &format!("{line}\n")),
            // Its command goes on until Ctrl-C (MG-REQ-1430.5).
            Message::Outcome(Outcome::Document(document)) if names_an_address(document) => {
                self.silence();
                write(&mut self.stdout, &format!("{}\n", document.value()))
            }
            Message::Outcome(Outcome::Document(document)) => self.document(document.value()),
            Message::Outcome(outcome) => match object(outcome) {
                // It is alone, whatever the exit code (MG-REQ-0699.3).
                Some(object) => {
                    self.silence();
                    write(&mut self.stdout, &format!("{object}\n"))
                }
                None => Ok(()),
            },
            Message::Relayed(line) => write(&mut self.stdout, &format!("{line}\n")),
            Message::OnlyRelayed => {
                self.silence();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Hears `message` without `--json`: `--quiet` shows only errors and `--verbose` adds a
    /// line per stage (MG-REQ-1347.3).
    fn person(&mut self, message: &Message<'_>) -> Result<(), CommandError> {
        let quiet = self.style.verbosity == Verbosity::Quiet;
        let language = self.style.language;
        let line = |text: &Text| text.render(language) + "\n";
        match message {
            Message::Diagnostic(resolved) => write(
                &mut self.stderr,
                &render(resolved, language, self.style.color),
            ),
            Message::Unexpected(text) => write(&mut self.stderr, &line(text)),
            Message::Question(text) => write(&mut self.stderr, &text.render(language)),
            // Without it `ui` serves nobody.
            Message::Outcome(outcome @ Outcome::Document(document))
                if quiet && names_an_address(document) =>
            {
                write(
                    &mut self.stdout,
                    &crate::text::of_outcome(self.command, outcome, language),
                )
            }
            Message::Outcome(Outcome::Document(document)) if quiet && for_programs(document) => {
                self.document(document.value())
            }
            Message::Outcome(outcome) if !quiet => write(
                &mut self.stdout,
                &crate::text::of_outcome(self.command, outcome, language),
            ),
            Message::Progress(text) if !quiet => write(&mut self.stdout, &line(text)),
            Message::Note(text) if !quiet => write(&mut self.stderr, &line(text)),
            Message::Stage { number, duration } if self.style.verbosity == Verbosity::Verbose => {
                let milliseconds = duration.as_millis().to_string();
                let stage = text!("cli-stage", number, milliseconds);
                write(&mut self.stderr, &line(&stage))
            }
            _ => Ok(()),
        }
    }
}

impl Listener for Terminal<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Message::Event(event) = message
            && event.value()["type"] == "run_started"
        {
            let name = event.value()["command"].as_str().unwrap_or_default();
            self.command = Command::named(name);
        }
        // `--version` and `--help` print text in every style (MG-REQ-1354.1).
        match message {
            Message::Outcome(Outcome::Version(version)) => {
                return write(&mut self.stdout, &format!("{BINARY} {version}\n"));
            }
            Message::Outcome(Outcome::Help(help)) => {
                return write(&mut self.stdout, &help.render(self.style.language));
            }
            _ => {}
        }
        if self.style.mode == Mode::Events {
            self.program(&message)
        } else {
            self.person(&message)
        }
    }

    fn transcript(&mut self) -> Transcript {
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Transcript {
            stdout: text(&self.stdout.copy),
            stderr: text(&self.stderr.copy),
        }
    }

    fn replay(&mut self, transcript: &Transcript) -> Result<(), CommandError> {
        write(&mut self.stdout, &transcript.stdout)?;
        write(&mut self.stderr, &transcript.stderr)
    }
}

/// Whether, with `--json`, `command` prints one document alone when it succeeds, so its events
/// are held back from standard output (MG-REQ-0261.1).
fn prints_one_document(command: Command) -> bool {
    matches!(
        command,
        Command::Audit
            | Command::Diff
            | Command::Fmt
            | Command::Lineage
            | Command::Migrate
            | Command::Rollback
            | Command::RunStatus
            | Command::Schedule
            | Command::ScheduleStatus
            | Command::Status
            | Command::Ui
            | Command::Why
    )
}

/// The one JSON object that is all a program reads of `outcome`, which has no contract
/// document; `None` when it reads the events.
fn object(outcome: &Outcome) -> Option<Value> {
    match outcome {
        Outcome::Formatted { changed } => Some(json!({ "changed": changed })),
        Outcome::StateMigrated {
            from,
            to,
            backup,
            changed,
        } => Some(json!({
            "from": from,
            "to": to,
            "backup": backup.as_ref().map(|path| path.display().to_string()),
            "changed": changed,
        })),
        Outcome::ProjectMigrated { changed, left, .. } => {
            let mut object = json!({ "changed": changed });
            if !left.is_empty() {
                object["left"] = left.iter().map(ToString::to_string).collect();
            }
            Some(object)
        }
        Outcome::Pieces(manifest) => Some(manifest.clone()),
        _ => None,
    }
}

/// Whether `document` is the address of the interface, which is said as soon as it listens.
fn names_an_address(document: &ValidDocument) -> bool {
    document.value()["contract"] == MergusUi::NAME
}

/// Whether `document` describes Mergus to programs and has no text for a person
/// (MG-REQ-1348).
fn for_programs(document: &ValidDocument) -> bool {
    document.value()["contract"] == "mergus_cli"
}

fn write(out: &mut dyn Write, text: &str) -> Result<(), CommandError> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|error| {
            CommandError::Internal(text!("cli-output-not-written", error = error.to_string()))
        })
}

#[cfg(test)]
mod tests;
