//! The end of a run: its audit entry, the finalizer's load of its journal, its report and
//! `run_finished` (MG-REQ-1055.1, MG-REQ-1102.3, MG-REQ-1102.6, MG-REQ-0277.1).

use mergus_contracts::generated::mergus_events_v1::{MergusEvents, MergusEventsType};
use mergus_contracts::{Told, text, validate_event};
use mergus_ops::JournalLock;

use super::{Message, Output};
use crate::commands::error::CommandError;
use crate::commands::exit;

impl Output<'_> {
    /// Reports that the run ends with exit `code`, after its audit entry (MG-REQ-1055.1). The
    /// finalizer loads the journal with `run_finished` into the ops tables and commits
    /// (MG-REQ-1102.3); when it cannot, the warning `MG-1101` comes before `run_finished`, the
    /// journal is kept and the exit code is unchanged (MG-REQ-0277.1).
    /// It ends in the order of MG-REQ-1102.6: it loads the journal with `run_finished` and
    /// commits, or, when it cannot, journals the warning `MG-1101`, its incident and then
    /// `run_finished`; it writes the report, deletes a loaded journal, then gives
    /// `run_finished` to the edge. It keeps the journal lock for the caller to release last.
    /// A listener that fails while it runs does not stop it: the failure is returned once it
    /// ended.
    pub(crate) fn finished(&mut self, code: u8) -> Result<(), CommandError> {
        self.listener.end();
        let duration_ms = self.audit_and_alerts(code)?;
        let event = self.run_finished(code, duration_ms)?;
        self.load_and_print(code, (event, duration_ms))?;
        self.listener.unheard()
    }

    /// Ends, as an internal error, a command whose listener stopped listening before its end:
    /// its journal gets the `run_finished` that nobody hears, and its locks, its lease and its
    /// scratch directory are freed. Does nothing for a command that ended or failed otherwise.
    pub(crate) fn abandoned(&mut self) {
        if self.listener.left_early() {
            // The command reports the first failure of its listener already.
            let _ = self.finished(exit::INTERNAL);
        }
    }

    /// The audit entry and the check of alerts, which come before `run_finished`; returns
    /// the duration `run_finished` reports.
    fn audit_and_alerts(&mut self, code: u8) -> Result<i64, CommandError> {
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
        Ok(duration_ms)
    }

    /// The finalizer's end after `run_finished`, `event`: the journal load and the report,
    /// the removal of the lease, then `run_finished` printed.
    fn load_and_print(
        &mut self,
        code: u8,
        (event, duration_ms): (MergusEvents, i64),
    ) -> Result<(), CommandError> {
        let Some(mut ops) = self.ops.take() else {
            let left = self.hand_over_done();
            self.emit(&event)?;
            return self.left_behind(&left);
        };
        let valid = validate_event(&event).map_err(|error| CommandError::Internal(error.text()))?;
        let printed = match ops.load(valid.value()) {
            Ok(expired) => {
                self.journal_lock = ops.close(Some(&expired));
                valid
            }
            Err(cause) => {
                // The warning takes the sequence number `run_finished` would have had.
                self.sequence -= 1;
                let warning = ops.kept(&cause);
                ops.incident(&cause)?;
                self.ops = Some(ops);
                self.diagnostic(&warning)?;
                let event = self.run_finished(code, duration_ms)?;
                let valid =
                    validate_event(&event).map_err(|error| CommandError::Internal(error.text()))?;
                if let Some(mut ops) = self.ops.take() {
                    ops.event(valid.value())?;
                    self.journal_lock = ops.close(None);
                }
                valid
            }
        };
        let left = self.hand_over_done();
        self.listener.hear(Message::Event(&printed))?;
        self.left_behind(&left)
    }

    /// The lock of the journal of the run, once its finalizer ended: the caller releases it
    /// last, after the idempotency result (MG-REQ-1102.6).
    pub(crate) fn take_journal_lock(&mut self) -> Option<JournalLock> {
        self.journal_lock.take()
    }

    /// The `run_finished` event of exit `code`, after `duration_ms`.
    fn run_finished(&mut self, code: u8, duration_ms: i64) -> Result<MergusEvents, CommandError> {
        // A run cancelled by Ctrl-C resumes from its candidates when run again (MG-REQ-0707).
        let retryable = exit::retryable(code)
            .or((code == exit::CANCELLED).then_some(true))
            .ok_or_else(|| CommandError::Internal(text!("runtime-no-exit-code", code)))?;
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
        event.result = self.result.take();
        let failed = ![exit::SUCCESS, exit::CANCELLED].contains(&code);
        event.failed_part = self.failed_part.filter(|_| failed);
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
