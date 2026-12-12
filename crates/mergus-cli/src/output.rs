//! What a command prints: events on standard output with `--json` (MG-REQ-0260, MG-REQ-0261),
//! otherwise errors in the layout of MG-REQ-1322 and, with `--verbose`, stage lines on
//! standard error (MG-REQ-1347).

use std::io::Write;
use std::time::Duration;

use mergus_contracts::generated::mergus_events_v1::{
    Actor, Location, MergusEvents, MergusEventsSeverity, MergusEventsType, Step,
};
use mergus_contracts::{Contract, ValidDocument, validate_event};
use mergus_ops::Planned;
use mergus_ports::{Clock, MonotonicTime, Random};
use mergus_runtime::StepEnd;

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::exit;
use crate::layout::render;
use crate::mode::{Mode, Verbosity};
use crate::ops::Ops;
use crate::run_id;
use crate::time::rfc3339;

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
}

impl<'a> Output<'a> {
    /// Starts the output of a run in `mode`, with colors when `color` is true.
    pub(crate) fn new(
        mode: Mode,
        color: bool,
        clock: &'a dyn Clock,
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

    /// Prints `text`, the result of a command for a person: on standard output, or on
    /// standard error with `--json` so that standard output holds only events; nothing with
    /// `--quiet` (MG-REQ-1347.3).
    pub(crate) fn report(&mut self, text: &str) -> Result<(), CliError> {
        if self.verbosity == Verbosity::Quiet {
            Ok(())
        } else if self.json {
            write(self.stderr, text)
        } else {
            write(self.stdout, text)
        }
    }

    /// Asks `question` on standard error.
    pub(crate) fn ask(&mut self, question: &str) -> Result<(), CliError> {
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

    /// Reports that `command` starts with the arguments `args`.
    pub(crate) fn started(&mut self, command: &str, args: &[String]) -> Result<(), CliError> {
        let mut event = self.event(MergusEventsType::RunStarted);
        event.command = Some(command.to_owned());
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

    /// Reports that the run ends with exit `code`, after its audit entry (MG-REQ-1055.1). The
    /// finalizer loads the journal with `run_finished` into the ops tables and commits
    /// (MG-REQ-1102.3); when it cannot, the warning `MG-1101` comes before `run_finished`, the
    /// journal is kept and the exit code is unchanged (MG-REQ-0277.1).
    pub(crate) fn finished(&mut self, code: u8) -> Result<(), CliError> {
        let actor = self
            .actor
            .as_ref()
            .and_then(|actor| serde_json::to_value(actor).ok());
        let audited =
            (self.ops.as_ref()).map(|ops| ops.audit(code, &self.environment, actor.as_ref()));
        if let Some(warning) = audited.transpose()?.flatten() {
            self.diagnostic(&warning)?;
        }
        let event = self.run_finished(code)?;
        let Some(mut ops) = self.ops.take() else {
            return self.emit(&event);
        };
        let valid =
            validate_event(&event).map_err(|error| CliError::Internal(error.to_string()))?;
        match ops.finish(valid.value()) {
            Ok(()) => self.print(valid.value()),
            Err(cause) => {
                // The warning takes the sequence number `run_finished` would have had.
                self.sequence -= 1;
                let warning = ops.kept(&cause);
                ops.incident(&cause)?;
                self.ops = Some(ops);
                self.diagnostic(&warning)?;
                let event = self.run_finished(code)?;
                self.emit(&event)
            }
        }
    }

    /// The `run_finished` event of exit `code`.
    fn run_finished(&mut self, code: u8) -> Result<MergusEvents, CliError> {
        // A run cancelled by Ctrl-C resumes from its candidates when run again (MG-REQ-0707).
        let retryable = exit::retryable(code)
            .or((code == exit::CANCELLED).then_some(true))
            .ok_or_else(|| CliError::Internal(format!("exit code {code} is not in the table")))?;
        let elapsed = self
            .clock
            .monotonic()
            .elapsed()
            .saturating_sub(self.started.elapsed());
        let mut event = self.event(MergusEventsType::RunFinished);
        event.status = Some(
            if code == exit::SUCCESS {
                "succeeded"
            } else {
                "failed"
            }
            .to_owned(),
        );
        event.exit_code = Some(i64::from(code));
        event.retryable = Some(retryable);
        event.duration_ms = Some(i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX));
        Ok(event)
    }

    /// Reports an internal error that the output itself cannot carry.
    pub(crate) fn internal(&mut self, error: &CliError) {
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
        }
    }

    /// Validates `event` (MG-REQ-0295), appends it to the journal (MG-REQ-1102.2), then,
    /// with `--json`, prints it as one line of standard output.
    pub(crate) fn emit(&mut self, event: &MergusEvents) -> Result<(), CliError> {
        let valid = validate_event(event).map_err(|error| CliError::Internal(error.to_string()))?;
        if let Some(ops) = self.ops.as_mut() {
            ops.event(valid.value())?;
        }
        self.print(valid.value())
    }

    /// With `--json`, prints `event` as one line of standard output.
    fn print(&mut self, event: &serde_json::Value) -> Result<(), CliError> {
        if !self.json {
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
