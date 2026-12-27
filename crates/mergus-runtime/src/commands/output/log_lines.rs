//! The log lines of a command beside its events (MG-REQ-1128).

use crate::commands::diagnostic::Resolved;
use mergus_ops::{Code, Field, Level, Name, log_line, rfc3339};
use mergus_ports::Clock;

use super::{Message, Output};
use crate::Served;
use crate::commands::error::CommandError;
use crate::commands::ops::Ops;
use mergus_contracts::{Diagnostic, TraceId};

/// The `event` and `message` of a warning or an error (MG-REQ-1128.2).
const DIAGNOSTIC: &str = "diagnostic";

/// The `event` and `message` of an internal error (MG-REQ-1128.3).
const INTERNAL_ERROR: &str = "internal_error";

/// The `event` and `message` of a request answered by the server of `ui`.
const REQUEST: &str = "request";

impl Output<'_> {
    /// Gives the log line of a request `served` (MG-REQ-1458.1).
    pub(crate) fn served(&mut self, served: &Served) -> Result<(), CommandError> {
        let line = served_line(self.clock, &self.run_id, served)?;
        self.listener.hear(Message::Log(&line))
    }

    /// Gives the lines the command wrote to its log file since the last call
    /// (MG-REQ-1128.1).
    pub(super) fn echo_log(&mut self) -> Result<(), CommandError> {
        let lines = self.ops.as_mut().map(Ops::take_log_lines);
        lines
            .unwrap_or_default()
            .iter()
            .try_for_each(|line| self.listener.hear(Message::Log(line)))
    }

    /// Reports `diagnostic` without an event: beside a document given alone (MG-REQ-1348),
    /// or after the last event. It is for a person, and one log line (MG-REQ-1128.2).
    pub(crate) fn aside(&mut self, diagnostic: &Diagnostic) -> Result<(), CommandError> {
        let diagnostic = &self.shown(diagnostic);
        let resolved = Resolved::of(diagnostic)?;
        let coded = (diagnostic.code, diagnostic.warning);
        let line = diagnostic_line(self.clock, (&self.run_id, self.trace.as_ref()), coded)?;
        self.listener.hear(Message::Log(&line))?;
        self.listener.hear(Message::Diagnostic(&resolved))
    }

    /// Gives the log line of an internal error, before the command ends (MG-REQ-1128.3).
    pub(crate) fn log_internal(&mut self) {
        if let Ok(line) = internal_line(self.clock, (&self.run_id, self.trace.as_ref())) {
            // Nothing is left to report a failure to say it to.
            let _ = self.listener.hear(Message::Log(&line));
        }
    }
}

/// The log line of a request that the server of `ui` answered: what was asked for by its route
/// and never by its path, and no value of it (MG-REQ-1431.6, MG-REQ-1458.1).
fn served_line(clock: &dyn Clock, run_id: &str, served: &Served) -> Result<String, CommandError> {
    let name =
        |text: &str| Name::new(text).map_err(|error| CommandError::Internal(error.to_string()));
    let fields = [
        (name("method")?, Field::Name(name(served.method)?)),
        (name("route")?, Field::Name(name(served.route)?)),
        (name("status")?, Field::Count(u64::from(served.status))),
        (name("duration_ms")?, Field::Duration(served.took)),
    ];
    let run = (run_id, served.trace.as_ref());
    line(clock, run, Level::Info, REQUEST, &fields)
}

/// The log line of the diagnostic `code` of the command `run`, its `run_id` and its trace, a warning or an error
/// (MG-REQ-1128.2).
pub(crate) fn diagnostic_line(
    clock: &dyn Clock,
    run: (&str, Option<&TraceId>),
    (code, warning): (&str, bool),
) -> Result<String, CommandError> {
    let refused = |error: mergus_ops::OpsError| CommandError::Internal(error.to_string());
    let field = (
        Name::new("code").map_err(refused)?,
        Field::Code(Code::new(code).map_err(refused)?),
    );
    let level = if warning { Level::Warn } else { Level::Error };
    line(clock, run, level, DIAGNOSTIC, &[field])
}

/// The log line of an internal error of the command `run` (MG-REQ-1128.3).
pub(crate) fn internal_line(
    clock: &dyn Clock,
    run: (&str, Option<&TraceId>),
) -> Result<String, CommandError> {
    line(clock, run, Level::Error, INTERNAL_ERROR, &[])
}

/// One log line, stamped by `clock`.
fn line(
    clock: &dyn Clock,
    run: (&str, Option<&TraceId>),
    level: Level,
    event: &str,
    fields: &[(Name, Field)],
) -> Result<String, CommandError> {
    let event = Name::new(event).map_err(|error| CommandError::Internal(error.to_string()))?;
    Ok(log_line(run, &rfc3339(clock.now()), level, &event, fields))
}
