//! The end of a run: its audit entry, the finalizer's load of its journal and `run_finished`
//! (MG-REQ-1055.1, MG-REQ-1102.3, MG-REQ-0277.1).

use mergus_contracts::generated::mergus_events_v1::{MergusEvents, MergusEventsType};
use mergus_contracts::validate_event;

use super::Output;
use crate::error::CliError;
use crate::exit;

impl Output<'_> {
    /// Reports that the run ends with exit `code`, after its audit entry (MG-REQ-1055.1). The
    /// finalizer loads the journal with `run_finished` into the ops tables and commits
    /// (MG-REQ-1102.3); when it cannot, the warning `MG-1101` comes before `run_finished`, the
    /// journal is kept and the exit code is unchanged (MG-REQ-0277.1).
    /// Then prints what the run held back (MG-REQ-0261.1).
    pub(crate) fn finished(&mut self, code: u8) -> Result<(), CliError> {
        self.end(code)?;
        self.release(code)
    }

    /// [`Output::finished`], before what was held back is printed.
    fn end(&mut self, code: u8) -> Result<(), CliError> {
        let (environment, actor) = (&self.environment, self.actor.as_ref());
        let audited = self
            .ops
            .as_ref()
            .map(|ops| ops.audit(code, environment, actor));
        if let Some(warning) = audited.transpose()?.flatten() {
            self.diagnostic(&warning)?;
        }
        // MG-REQ-1124.6: the check of alerts, whose warnings come before `run_finished`; it
        // judges the duration `run_finished` reports.
        let duration_ms = self.duration_ms();
        let alerted = self
            .ops
            .as_ref()
            .map(|ops| ops.alerts(code, &self.environment, duration_ms));
        for warning in alerted.unwrap_or_default() {
            self.diagnostic(&warning)?;
        }
        let event = self.run_finished(code, duration_ms)?;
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
                let event = self.run_finished(code, duration_ms)?;
                self.emit(&event)
            }
        }
    }

    /// The `run_finished` event of exit `code`, after `duration_ms`.
    fn run_finished(&mut self, code: u8, duration_ms: i64) -> Result<MergusEvents, CliError> {
        // A run cancelled by Ctrl-C resumes from its candidates when run again (MG-REQ-0707).
        let retryable = exit::retryable(code)
            .or((code == exit::CANCELLED).then_some(true))
            .ok_or_else(|| CliError::Internal(format!("exit code {code} is not in the table")))?;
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
        event.duration_ms = Some(duration_ms);
        Ok(event)
    }

    /// The milliseconds since the run started.
    fn duration_ms(&self) -> i64 {
        let elapsed = self
            .clock
            .monotonic()
            .elapsed()
            .saturating_sub(self.started.elapsed());
        i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
    }
}
