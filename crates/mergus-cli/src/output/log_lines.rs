//! Standard error with `--json`: only log lines (MG-REQ-1128).

use std::io::Write;

use mergus_ops::{Code, Field, Level, Name, log_line, rfc3339};
use mergus_ports::Clock;

use super::{Output, write};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::layout::render;
use crate::ops::Ops;

/// The `event` and `message` of a warning or an error (MG-REQ-1128.2).
const DIAGNOSTIC: &str = "diagnostic";

/// The `event` and `message` of an internal error (MG-REQ-1128.3).
const INTERNAL_ERROR: &str = "internal_error";

impl Output<'_> {
    /// With `--json`, writes to standard error the lines the command wrote to its log file
    /// since the last call (MG-REQ-1128.1).
    pub(super) fn echo_log(&mut self) -> Result<(), CliError> {
        let lines = self.ops.as_mut().map(Ops::take_log_lines);
        if !self.json {
            return Ok(());
        }
        lines
            .unwrap_or_default()
            .iter()
            .try_for_each(|line| write(self.stderr, &format!("{line}\n")))
    }

    /// Writes the log line of the diagnostic `code` (MG-REQ-1128.2).
    fn log_diagnostic(&mut self, code: &str, warning: bool) -> Result<(), CliError> {
        diagnostic_line(self.stderr, self.clock, &self.run_id, (code, warning))
    }

    /// Prints `diagnostic` on standard error alone, without an event: beside a document that
    /// standard output holds alone (MG-REQ-1348). It is for a person, or with `--json` one log
    /// line (MG-REQ-1128.2).
    pub(crate) fn aside(&mut self, diagnostic: &Diagnostic) -> Result<(), CliError> {
        if self.json {
            return self.log_diagnostic(diagnostic.code, diagnostic.warning);
        }
        let diagnostic = self.shown(diagnostic);
        let resolved = diagnostic.resolve()?;
        write(self.stderr, &render(&resolved, self.color))
    }

    /// Reports an internal error that the output itself cannot carry; nothing with `--json`,
    /// where the log line of [`Output::log_internal`] reports it (MG-REQ-1128.3).
    pub(crate) fn internal(&mut self, error: &CliError) {
        if self.json {
            return;
        }
        let diagnostic = self.shown(&Diagnostic::of_cli(error));
        let text = match diagnostic.resolve() {
            Ok(resolved) => render(&resolved, self.color),
            Err(_) => format!("error[{}]: {}\n", error.code(), diagnostic.message),
        };
        // Nothing is left to report a failure to write standard error to.
        let _ = write(self.stderr, &text);
    }

    /// With `--json`, writes the log line of an internal error, before the command ends
    /// (MG-REQ-1128.3).
    pub(crate) fn log_internal(&mut self) {
        if self.json {
            log_internal(self.stderr, self.clock, &self.run_id);
        }
    }
}

/// Writes to `stderr` the log line of the diagnostic `code` of the command `run_id`, a
/// warning or an error (MG-REQ-1128.2).
pub(crate) fn diagnostic_line(
    stderr: &mut dyn Write,
    clock: &dyn Clock,
    run_id: &str,
    (code, warning): (&str, bool),
) -> Result<(), CliError> {
    let refused = |error: mergus_ops::OpsError| CliError::Internal(error.to_string());
    let field = (
        Name::new("code").map_err(refused)?,
        Field::Code(Code::new(code).map_err(refused)?),
    );
    let level = if warning { Level::Warn } else { Level::Error };
    line(stderr, clock, run_id, level, DIAGNOSTIC, &[field])
}

/// Writes to `stderr` the log line of an internal error of the command `run_id`
/// (MG-REQ-1128.3). Nothing is left to report a failure to write it to.
pub(crate) fn log_internal(stderr: &mut dyn Write, clock: &dyn Clock, run_id: &str) {
    let _ = line(stderr, clock, run_id, Level::Error, INTERNAL_ERROR, &[]);
}

/// Writes one log line, stamped by `clock`, to `stderr`.
fn line(
    stderr: &mut dyn Write,
    clock: &dyn Clock,
    run_id: &str,
    level: Level,
    event: &str,
    fields: &[(Name, Field)],
) -> Result<(), CliError> {
    let event = Name::new(event).map_err(|error| CliError::Internal(error.to_string()))?;
    let line = log_line(run_id, &rfc3339(clock.now()), level, &event, fields);
    write(stderr, &format!("{line}\n"))
}
