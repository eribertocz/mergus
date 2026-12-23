//! What a command prints: events on standard output with `--json` (MG-REQ-0260, MG-REQ-0261),
//! otherwise errors in the layout of MG-REQ-1322 and, with `--verbose`, stage lines on
//! standard error (MG-REQ-1347). With `--json`, standard error holds only log lines
//! (MG-REQ-1128).

use std::io::Write;
use std::time::Duration;

use mergus_contracts::generated::mergus_events_v1::{
    Actor, CommandResult, Location, MergusEvents, MergusEventsSeverity, MergusEventsType, Step,
};
use mergus_contracts::{Contract, ValidDocument, validate_event};
use mergus_ops::{Planned, rfc3339};
use mergus_ports::{Clock, FileSystem, MonotonicTime, Random};
use mergus_runtime::StepEnd;

use crate::commands::Command;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::layout::render;
use crate::mode::{Mode, Verbosity};
use crate::ops::Ops;
use crate::run_id;

mod finish;
mod handover;
mod held;
mod log_lines;
pub(crate) mod preview;
mod result;

pub(crate) use log_lines::{diagnostic_line, log_internal};
pub(crate) use result::{no_result, parameters};

/// The output of one command run.
pub(crate) struct Output<'a> {
    json: bool,
    color: bool,
    verbosity: Verbosity,
    clock: &'a dyn Clock,
    environment: String,
    run_id: String,
    sequence: i64,
    started: MonotonicTime,
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
    /// The lines printed on standard error after the diagnostics.
    after: Vec<String>,
    /// The journal and the log of a command run in a project (MG-REQ-1102).
    ops: Option<Ops<'a>>,
    /// Who started a command that changes something, set on its every event (MG-REQ-1108).
    actor: Option<Actor>,
    /// The events a command that prints one document holds back until it ends
    /// (MG-REQ-0261.1), and that document once it has one.
    held: Option<held::Held>,
    /// The lock of the journal, once the finalizer ended (MG-REQ-1102.6).
    journal_lock: Option<mergus_ops::JournalLock>,
    /// Whether a confirmation was refused, by `MG-1317` or `MG-1318` (MG-REQ-1307.5).
    refused: bool,
    /// The file system the finalizer removes the lease through.
    files: &'a dyn FileSystem,
    /// What the finalizer removes after the report (MG-REQ-1102.6).
    handed: handover::Handed,
    /// What the command made, for `run_finished` (MG-REQ-0265).
    result: Option<CommandResult>,
}

impl<'a> Output<'a> {
    /// Starts the output of a run in `mode`, with colors when `color` is true.
    pub(crate) fn new(
        mode: Mode,
        color: bool,
        (clock, files): (&'a dyn Clock, &'a dyn FileSystem),
        random: &dyn Random,
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
    ) -> Self {
        Self {
            json: mode == Mode::Events,
            color,
            verbosity: Verbosity::Normal,
            clock,
            environment: mergus_project::PROD.to_owned(),
            run_id: run_id::draw(random),
            sequence: 0,
            started: clock.monotonic(),
            stdout,
            stderr,
            after: Vec::new(),
            ops: None,
            actor: None,
            held: None,
            journal_lock: None,
            refused: false,
            files,
            handed: handover::Handed::default(),
            result: None,
        }
    }

    /// Journals every later event in `ops` (MG-REQ-1102.1), each naming `actor`, who started
    /// the command (MG-REQ-1107.1, MG-REQ-1108).
    pub(crate) fn attach(&mut self, ops: Option<Ops<'a>>, actor: Actor) {
        self.ops = ops;
        self.actor = Some(actor);
    }

    /// Keeps, for the run report of a journaled run, what it takes from its plan and stage 4
    /// (MG-REQ-1106).
    pub(crate) fn planned(&mut self, update: impl FnOnce(&mut Planned)) {
        if let Some(ops) = self.ops.as_mut() {
            update(ops.planned());
        }
    }

    /// Sets the environment every event names (MG-REQ-0296.5, MG-REQ-1206.3).
    pub(crate) fn set_environment(&mut self, environment: &str) {
        environment.clone_into(&mut self.environment);
    }

    /// Whether the run prints events (`--json`).
    pub(crate) fn json(&self) -> bool {
        self.json
    }

    /// Keeps `line` to print on standard error after the diagnostics, such as the guarantee
    /// of a gold table (MG-REQ-0522.2).
    pub(crate) fn after_diagnostics(&mut self, line: String) {
        self.after.push(line);
    }

    /// Prints the lines kept by [`Output::after_diagnostics`]; nothing with `--quiet`, which
    /// shows only errors (MG-REQ-1347.3).
    pub(crate) fn print_after_diagnostics(&mut self) -> Result<(), CliError> {
        let lines = std::mem::take(&mut self.after);
        if self.verbosity == Verbosity::Quiet {
            return Ok(());
        }
        lines
            .iter()
            .try_for_each(|line| write(self.stderr, &format!("{line}\n")))
    }

    /// Sets how much human output the rest of the run shows.
    pub(crate) fn set_verbosity(&mut self, verbosity: Verbosity) {
        self.verbosity = verbosity;
    }

    /// Reports, with `--verbose` and without `--json`, that stage `number` took `duration`.
    pub(crate) fn stage(&mut self, number: u8, duration: Duration) -> Result<(), CliError> {
        if self.json || self.verbosity != Verbosity::Verbose {
            return Ok(());
        }
        write(
            self.stderr,
            &format!("stage {number}: {} ms\n", duration.as_millis()),
        )
    }

    /// Prints `text`, the result of a command for a person, on standard output; nothing with
    /// `--quiet` (MG-REQ-1347.3), and nothing with `--json`, whose standard output holds only
    /// events (MG-REQ-0261) and whose standard error holds only log lines (MG-REQ-1128.4).
    pub(crate) fn report(&mut self, text: &str) -> Result<(), CliError> {
        if self.json || self.verbosity == Verbosity::Quiet {
            Ok(())
        } else {
            write(self.stdout, text)
        }
    }

    /// Asks `question` on standard error; nothing with `--json`, which has no prompt
    /// (MG-REQ-1128.4).
    pub(crate) fn ask(&mut self, question: &str) -> Result<(), CliError> {
        if self.json {
            return Ok(());
        }
        write(self.stderr, question)
    }

    /// Prints `document` alone, as one line of standard output (MG-REQ-1348).
    pub(crate) fn document(&mut self, document: &ValidDocument) -> Result<(), CliError> {
        write(self.stdout, &format!("{}\n", document.value()))
    }

    /// The `run_id` of the events of this run (MG-REQ-0296.1).
    pub(crate) fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Reports that `command` starts with the arguments `args`. With `--json`, the events of
    /// a command that prints one document are held back from then on (MG-REQ-0261.1).
    pub(crate) fn started(&mut self, command: Command, args: &[String]) -> Result<(), CliError> {
        if command.holds_events() {
            self.hold_events();
        }
        let mut event = self.event(MergusEventsType::RunStarted);
        event.command = Some(command.name().to_owned());
        event.arguments = Some(args.to_vec());
        event.environment = Some(self.environment.clone());
        self.emit(&event)
    }

    /// Reports, with `--json`, that the plan of `steps` is ready (MG-REQ-0746).
    pub(crate) fn plan_ready(&mut self, steps: Vec<Step>) -> Result<(), CliError> {
        let mut event = self.event(MergusEventsType::PlanReady);
        event.environment = Some(self.environment.clone());
        event.steps = Some(steps);
        self.emit(&event)
    }

    /// Reports, with `--json`, that the step `step_id` of `model` starts on `engine`
    /// (MG-REQ-0710.2).
    pub(crate) fn step_started(
        &mut self,
        step_id: &str,
        model: &str,
        engine: &str,
    ) -> Result<(), CliError> {
        let mut event = self.event(MergusEventsType::StepStarted);
        event.step_id = Some(step_id.to_owned());
        event.model = Some(model.to_owned());
        event.engine = Some(engine.to_owned());
        self.emit(&event)
    }

    /// Reports, with `--json`, that the step `step_id` of `model` ended as `end` says, after
    /// `duration` (MG-REQ-0710.2).
    pub(crate) fn step_finished(
        &mut self,
        step_id: &str,
        model: &str,
        end: &StepEnd,
        duration: Duration,
    ) -> Result<(), CliError> {
        let count = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
        let mut event = self.event(MergusEventsType::StepFinished);
        event.step_id = Some(step_id.to_owned());
        event.model = Some(model.to_owned());
        event.status = Some(if end.succeeded { "succeeded" } else { "failed" }.to_owned());
        event.rows = Some(count(end.rows));
        event.bytes = Some(count(end.bytes));
        event.duration_ms = Some(i64::try_from(duration.as_millis()).unwrap_or(i64::MAX));
        self.emit(&event)
    }

    /// Reports that the pointer of the environment names the manifest `manifest_id`.
    pub(crate) fn published(&mut self, manifest_id: &str) -> Result<(), CliError> {
        let mut event = self.event(MergusEventsType::Published);
        event.environment = Some(self.environment.clone());
        event.manifest_id = Some(manifest_id.to_owned());
        self.emit(&event)
    }

    /// Whether the command stopped on a refused confirmation (MG-REQ-1307.5).
    pub(crate) fn refused(&self) -> bool {
        self.refused
    }

    /// The journal of the run, when it has one.
    pub(crate) fn ops(&mut self) -> Option<&mut Ops<'a>> {
        self.ops.as_mut()
    }

    /// The clock of the run.
    pub(crate) fn clock(&self) -> &'a dyn Clock {
        self.clock
    }

    /// Reports `diagnostic` and returns the exit code it calls for.
    pub(crate) fn diagnostic(&mut self, diagnostic: &Diagnostic) -> Result<u8, CliError> {
        let resolved = diagnostic.resolve()?;
        if crate::confirm::REFUSALS.contains(&diagnostic.code) {
            self.refused = true;
        }
        {
            let mut event = self.event(MergusEventsType::Diagnostic);
            event.code = Some(diagnostic.code.to_owned());
            event.severity = Some(if diagnostic.warning {
                MergusEventsSeverity::Warning
            } else {
                MergusEventsSeverity::Error
            });
            event.message = Some(diagnostic.message.clone());
            event.location = diagnostic.location.as_ref().and_then(|at| {
                at.line.map(|line| Location {
                    file: at.file.clone(),
                    line: number(line),
                    column: at.column.map(number),
                })
            });
            event.hint = Some(resolved.hint.clone());
            event.next = (!diagnostic.next.is_empty()).then(|| diagnostic.next.clone());
            self.emit(&event)?;
        }
        if !self.json {
            write(self.stderr, &render(&resolved, self.color))?;
        }
        Ok(resolved.exit_code)
    }

    /// Reports the warnings `MG-1101` of opening the ops of the run: journals kept again,
    /// or a journal the ops directory cannot hold (MG-REQ-0277.1, MG-REQ-1102.5).
    pub(crate) fn ops_warnings(&mut self) -> Result<(), CliError> {
        let warnings = self
            .ops
            .as_mut()
            .map(Ops::take_warnings)
            .unwrap_or_default();
        for warning in &warnings {
            self.diagnostic(warning)?;
        }
        Ok(())
    }

    /// Reports an internal error that the output itself cannot carry; nothing with `--json`,
    /// where the log line of [`Output::log_internal`] reports it (MG-REQ-1128.3).
    pub(crate) fn internal(&mut self, error: &CliError) {
        if self.json {
            return;
        }
        let diagnostic = Diagnostic::of_cli(error);
        let text = match diagnostic.resolve() {
            Ok(resolved) => render(&resolved, self.color),
            Err(_) => format!("error[{}]: {error}\n", error.code()),
        };
        // Nothing is left to report a failure to write standard error to.
        let _ = write(self.stderr, &text);
    }

    /// An event of `kind` with the common fields, the next sequence number and the time now.
    pub(crate) fn event(&mut self, kind: MergusEventsType) -> MergusEvents {
        self.sequence += 1;
        MergusEvents {
            contract: MergusEvents::NAME.to_owned(),
            contract_version: i64::from(MergusEvents::VERSION),
            r#type: kind,
            run_id: self.run_id.clone(),
            sequence: self.sequence,
            timestamp: rfc3339(self.clock.now()),
            actor: self.actor.clone(),
            command: None,
            arguments: None,
            environment: None,
            steps: None,
            step_id: None,
            model: None,
            engine: None,
            status: None,
            rows: None,
            bytes: None,
            duration_ms: None,
            code: None,
            severity: None,
            message: None,
            location: None,
            hint: None,
            next: None,
            test: None,
            failing_rows: None,
            manifest_id: None,
            exit_code: None,
            retryable: None,
            result: None,
        }
    }

    /// Validates `event` (MG-REQ-0295), appends it to the journal (MG-REQ-1102.2), then,
    /// with `--json`, prints it as one line of standard output.
    pub(crate) fn emit(&mut self, event: &MergusEvents) -> Result<(), CliError> {
        let valid = validate_event(event).map_err(|error| CliError::Internal(error.to_string()))?;
        if let Some(ops) = self.ops.as_mut() {
            ops.event(valid.value())?;
        }
        self.echo_log()?;
        self.print(valid.value())
    }

    /// With `--json`, prints `event` as one line of standard output.
    fn print(&mut self, event: &serde_json::Value) -> Result<(), CliError> {
        if !self.json {
            return Ok(());
        }
        if let Some(held) = self.held.as_mut() {
            held.events.push(format!("{event}\n"));
            return Ok(());
        }
        write(self.stdout, &format!("{event}\n"))
    }
}

/// A line or a column as an event field.
fn number(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn write(out: &mut dyn Write, text: &str) -> Result<(), CliError> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|error| CliError::Internal(format!("the output cannot be written: {error}")))
}
