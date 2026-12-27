//! What a command says while it runs: its events, made and journaled here (MG-REQ-0260,
//! MG-REQ-1102), and what a person or a log gets beside them, all given to the [`Listener`]
//! of the edge in the order they happen.

use std::time::Duration;

use crate::commands::diagnostic::Resolved;
use mergus_contracts::generated::mergus_events_v1::{
    Actor, CommandResult, Location, MergusEvents, MergusEventsSeverity, MergusEventsType, Step,
};
use mergus_cycle::StepEnd;
use mergus_ops::{Planned, rfc3339};
use mergus_ports::{Clock, FileSystem, MonotonicTime, Random};

use crate::commands::error::{CommandError, unexpected};
use crate::commands::ops::Ops;
use crate::commands::run_id;
use crate::commands::table::{Command, LANG};
use crate::{Done, Listener, Message, Outcome};
use mergus_contracts::{Contract, Diagnostic, Language, Text, Told, TraceId, validate_event};

mod audience;
mod finish;
mod handover;
mod hidden;
mod log_lines;
mod result;

use audience::Audience;
pub(crate) use log_lines::{diagnostic_line, internal_line};
pub(crate) use result::no_result;

/// The output of one command run.
pub(crate) struct Output<'a> {
    /// The edge that asked for the command.
    listener: Audience<'a>,
    /// Whether the edge asked for documents and events, not for text (`--json`).
    json: bool,
    /// The language `--lang` asks for (MG-REQ-1320.1).
    language: Option<Language>,
    clock: &'a dyn Clock,
    environment: String,
    run_id: String,
    /// The trace the command belongs to (MG-REQ-1458.1).
    trace: Option<TraceId>,
    sequence: i64,
    started: MonotonicTime,
    /// The lines a person reads after the diagnostics.
    after: Vec<Text>,
    /// The journal and the log of a command run in a project (MG-REQ-1102).
    ops: Option<Ops<'a>>,
    /// Who started a command that changes something, set on its every event (MG-REQ-1108).
    actor: Option<Actor>,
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
    /// The secrets of the arguments, which nothing shows (MG-REQ-1002).
    hidden: hidden::Hidden,
    /// What the command made, for its caller.
    outcome: Option<Outcome>,
    /// The errors and warnings reported, for its caller.
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Output<'a> {
    /// Starts the output of a run, heard by `listener`, which wants documents and events
    /// when `json` is true.
    pub(crate) fn new(
        listener: Box<dyn Listener + 'a>,
        json: bool,
        (clock, files): (&'a dyn Clock, &'a dyn FileSystem),
        random: &dyn Random,
    ) -> Self {
        Self {
            listener: Audience::new(listener),
            json,
            language: None,
            clock,
            environment: mergus_project::PROD.to_owned(),
            run_id: run_id::draw(random),
            trace: None,
            sequence: 0,
            started: clock.monotonic(),
            after: Vec::new(),
            ops: None,
            actor: None,
            journal_lock: None,
            refused: false,
            files,
            handed: handover::Handed::default(),
            result: None,
            hidden: hidden::Hidden::default(),
            outcome: None,
            diagnostics: Vec::new(),
        }
    }

    /// This output, whose every event and log line carries `trace` (MG-REQ-1458.1).
    pub(crate) fn traced(self, trace: Option<TraceId>) -> Self {
        Self { trace, ..self }
    }

    /// This output, whose events say `message` and `hint` in `language`, the one `--lang` asks
    /// for (MG-REQ-1320.1).
    pub(crate) fn spoken(self, language: Option<Language>) -> Self {
        Self { language, ..self }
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
        self.environment = hidden::argument(environment);
    }

    /// Whether the run prints events (`--json`).
    pub(crate) fn json(&self) -> bool {
        self.json
    }

    /// Keeps `line` to print on standard error after the diagnostics, such as the guarantee
    /// of a gold table (MG-REQ-0522.2).
    pub(crate) fn after_diagnostics(&mut self, line: Text) {
        self.after.push(line);
    }

    /// Says `line`, a note for a person beside what the command made.
    pub(crate) fn note(&mut self, line: &Text) -> Result<(), CommandError> {
        self.listener.hear(Message::Note(line))
    }

    /// Says the lines kept by [`Output::after_diagnostics`].
    pub(crate) fn print_after_diagnostics(&mut self) -> Result<(), CommandError> {
        std::mem::take(&mut self.after)
            .iter()
            .try_for_each(|line| self.listener.hear(Message::Note(line)))
    }

    /// Reports that stage `number` took `duration`.
    pub(crate) fn stage(&mut self, number: u8, duration: Duration) -> Result<(), CommandError> {
        self.listener.hear(Message::Stage { number, duration })
    }

    /// Shows `question` to the person who answers it.
    pub(crate) fn ask(&mut self, question: &Text) -> Result<(), CommandError> {
        self.listener.hear(Message::Question(question))
    }

    /// Gives `outcome`, what the command made; a [`CommandResult`] is also kept for
    /// `run_finished`, whatever the exit code (MG-REQ-0265.1). Only commands that write no
    /// journal have one (MG-REQ-0265.6).
    pub(crate) fn outcome(&mut self, outcome: Outcome) -> Result<(), CommandError> {
        if let Outcome::Result(result) = &outcome {
            self.result = Some((**result).clone());
        }
        self.listener.hear(Message::Outcome(&outcome))?;
        self.outcome = Some(outcome);
        Ok(())
    }

    /// Says that the command relayed events and has none of its own to show
    /// (MG-REQ-0748.5).
    pub(crate) fn only_relayed(&mut self) -> Result<(), CommandError> {
        self.listener.hear(Message::OnlyRelayed)
    }

    /// Says `line`, what happened while the command goes on.
    pub(crate) fn progress(&mut self, line: &Text) -> Result<(), CommandError> {
        self.listener.hear(Message::Progress(line))
    }

    /// Relays `line`, one line of the event stream of a run `schedule` started, as it is
    /// (MG-REQ-0748.5).
    pub(crate) fn passthrough(&mut self, line: &str) -> Result<(), CommandError> {
        self.listener.hear(Message::Relayed(line))
    }

    /// How the command ended with `exit_code`, for its caller.
    pub(crate) fn done(&mut self, exit_code: u8) -> Done {
        Done {
            run_id: Some(self.run_id.clone()),
            exit_code,
            outcome: self.outcome.take(),
            diagnostics: std::mem::take(&mut self.diagnostics),
        }
    }

    /// The `run_id` of the events of this run (MG-REQ-0296.1).
    pub(crate) fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Reports that `command` starts with the arguments `args`.
    pub(crate) fn started(
        &mut self,
        command: Command,
        args: &[String],
    ) -> Result<(), CommandError> {
        let mut event = self.event(MergusEventsType::RunStarted);
        event.command = Some(command.name().to_owned());
        event.arguments = Some(hidden::arguments(&without_language(args)));
        event.environment = Some(self.environment.clone());
        self.emit(&event)
    }

    /// Reports, with `--json`, that the plan of `steps` is ready (MG-REQ-0746).
    pub(crate) fn plan_ready(&mut self, steps: Vec<Step>) -> Result<(), CommandError> {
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
    ) -> Result<(), CommandError> {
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
    ) -> Result<(), CommandError> {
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
    pub(crate) fn published(&mut self, manifest_id: &str) -> Result<(), CommandError> {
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
    pub(crate) fn diagnostic(&mut self, diagnostic: &Diagnostic) -> Result<u8, CommandError> {
        let diagnostic = &self.shown(diagnostic);
        let resolved = Resolved::of(diagnostic)?;
        if crate::commands::confirm::REFUSALS.contains(&diagnostic.code) {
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
            event.message = Some(diagnostic.message.to_string());
            event.location = diagnostic.location.as_ref().and_then(|at| {
                at.line.map(|line| Location {
                    file: at.file.clone(),
                    line: number(line),
                    column: at.column.map(number),
                })
            });
            event.hint = Some(resolved.hint(Language::English));
            event.next = (!diagnostic.next.is_empty()).then(|| diagnostic.next.clone());
            self.keep(&event)?;
            // MG-REQ-1320.1: only `--lang` changes them, and only for who asked.
            if let Some(language) = self.language {
                event.message = Some(diagnostic.message.render(language));
                event.hint = Some(resolved.hint(language));
            }
            self.say(&event)?;
        }
        self.listener.hear(Message::Diagnostic(&resolved))?;
        self.diagnostics.push(diagnostic.clone());
        Ok(resolved.exit_code)
    }

    /// Reports the warnings `MG-1101` of opening the ops of the run: journals kept again,
    /// or a journal the ops directory cannot hold (MG-REQ-0277.1, MG-REQ-1102.5).
    pub(crate) fn ops_warnings(&mut self) -> Result<(), CommandError> {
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

    /// Reports an internal error that no event can carry, for a person and as the log line of
    /// MG-REQ-1128.3.
    pub(crate) fn internal(&mut self, error: &CommandError) {
        // Nothing is left to report a failure to say it to.
        let diagnostic = self.shown(&Diagnostic::from(error));
        let _ = match Resolved::of(&diagnostic) {
            Ok(resolved) => self.listener.hear(Message::Diagnostic(&resolved)),
            Err(_) => self.listener.hear(Message::Unexpected(&unexpected(error))),
        };
        self.diagnostics.push(diagnostic);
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
            trace_id: self.trace.as_ref().map(ToString::to_string),
        }
    }

    /// Validates `event` (MG-REQ-0295), appends it to the journal (MG-REQ-1102.2), then gives
    /// it to the edge.
    pub(crate) fn emit(&mut self, event: &MergusEvents) -> Result<(), CommandError> {
        self.keep(event)?;
        self.say(event)
    }

    /// Keeps `event` in the journal, in English.
    fn keep(&mut self, event: &MergusEvents) -> Result<(), CommandError> {
        let valid = validate_event(event).map_err(|error| CommandError::Internal(error.text()))?;
        if let Some(ops) = self.ops.as_mut() {
            ops.event(valid.value())?;
        }
        self.echo_log()
    }

    /// Gives `event` to the listener.
    fn say(&mut self, event: &MergusEvents) -> Result<(), CommandError> {
        let valid = validate_event(event).map_err(|error| CommandError::Internal(error.text()))?;
        self.listener.hear(Message::Event(&valid))
    }
}

/// `args` without `--lang`, which changes no result and so is in no event (MG-REQ-1320).
fn without_language(args: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(args.len());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == LANG {
            args.next();
        } else if !arg.starts_with(&format!("{LANG}=")) {
            kept.push(arg.clone());
        }
    }
    kept
}

/// A line or a column as an event field.
fn number(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
