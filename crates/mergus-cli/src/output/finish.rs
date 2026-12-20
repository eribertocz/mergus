//! The end of a run: its audit entry, the finalizer's load of its journal, its report and
//! `run_finished` (MG-REQ-1055.1, MG-REQ-1102.3, MG-REQ-1102.6, MG-REQ-0277.1).

use mergus_contracts::generated::mergus_events_v1::{MergusEvents, MergusEventsType};
use mergus_contracts::validate_event;

use std::path::PathBuf;

use mergus_ops::JournalLock;
use mergus_runtime::{Detached, gold_catalog};

use super::Output;
use crate::error::CliError;
use crate::exit;

/// The lease of a run, kept for its finalizer.
#[derive(Debug)]
pub(crate) struct KeptLease {
    /// The project root.
    root: PathBuf,
    /// The location of its gold.
    location: String,
    lease: Detached,
}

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

    /// [`Output::finished`], before what was held back is printed. The finalizer ends in the
    /// order of MG-REQ-1102.6: it loads the journal with `run_finished` and commits, or, when
    /// it cannot, journals the warning `MG-1101`, its incident and then `run_finished`; it
    /// writes the report, deletes a loaded journal, then prints `run_finished`. It keeps the
    /// journal lock for the caller to release last.
    fn end(&mut self, code: u8) -> Result<(), CliError> {
        let duration_ms = self.audit_and_alerts(code)?;
        let event = self.run_finished(code, duration_ms)?;
        self.load_and_print(code, (event, duration_ms))
    }

    /// The audit entry and the check of alerts, which come before `run_finished`; returns
    /// the duration `run_finished` reports.
    fn audit_and_alerts(&mut self, code: u8) -> Result<i64, CliError> {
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
    ) -> Result<(), CliError> {
        let Some(mut ops) = self.ops.take() else {
            self.remove_lease()?;
            return self.emit(&event);
        };
        let valid =
            validate_event(&event).map_err(|error| CliError::Internal(error.to_string()))?;
        let printed = match ops.load(valid.value()) {
            Ok(expired) => {
                self.journal_lock = ops.close(Some(&expired));
                valid.value().clone()
            }
            Err(cause) => {
                // The warning takes the sequence number `run_finished` would have had.
                self.sequence -= 1;
                let warning = ops.kept(&cause);
                ops.incident(&cause)?;
                self.ops = Some(ops);
                self.diagnostic(&warning)?;
                let event = self.run_finished(code, duration_ms)?;
                let valid = validate_event(&event)
                    .map_err(|error| CliError::Internal(error.to_string()))?;
                if let Some(mut ops) = self.ops.take() {
                    ops.event(valid.value())?;
                    self.journal_lock = ops.close(None);
                }
                valid.value().clone()
            }
        };
        self.remove_lease()?;
        self.print(&printed)
    }

    /// Keeps the lease of the run, in the gold at `location` of the project at `root`, for
    /// the finalizer to remove after the report (MG-REQ-1102.6).
    pub(crate) fn keep_lease(&mut self, (root, location): (PathBuf, String), lease: Detached) {
        self.lease = Some(KeptLease {
            root,
            location,
            lease,
        });
    }

    /// Removes the lease kept, if any. A failure is a warning on standard error: the
    /// journal is closed, and the lease left behind expires (MG-REQ-0734.4).
    fn remove_lease(&mut self) -> Result<(), CliError> {
        let Some(kept) = self.lease.take() else {
            return Ok(());
        };
        let catalog = gold_catalog(self.files, &kept.root, &kept.location);
        match kept.lease.release(&catalog, self.clock) {
            Ok(()) => Ok(()),
            Err(error) => self.aside(&crate::execution::lease::removal(&error)),
        }
    }

    /// The lock of the journal of the run, once its finalizer ended: the caller releases it
    /// last, after the idempotency result (MG-REQ-1102.6).
    pub(crate) fn take_journal_lock(&mut self) -> Option<JournalLock> {
        self.journal_lock.take()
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
