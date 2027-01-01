//! What a child run writes, and its end.

use std::sync::mpsc;

use serde_json::Value;

use super::{POLL, Running, ScheduleOutput, Scheduler};
use crate::ScheduleError;
use crate::decision::TableDecision;
use crate::outcome;

impl Scheduler<'_> {
    /// Passes the lines the child wrote so far on, and records its `run_id`.
    pub(super) fn drain(
        &self,
        run: &Running,
        out: &mut dyn ScheduleOutput,
    ) -> Result<(), ScheduleError> {
        while let Ok(line) = run.lines.try_recv() {
            self.line(&line, out)?;
        }
        Ok(())
    }

    /// Passes every line left on, once the child ended.
    pub(super) fn drain_to_end(
        &self,
        run: &Running,
        out: &mut dyn ScheduleOutput,
    ) -> Result<(), ScheduleError> {
        loop {
            match run.lines.recv_timeout(POLL) {
                Ok(line) => self.line(&line, out)?,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // A grandchild may hold the pipe open; the run itself has ended.
                    return Ok(());
                }
            }
        }
    }

    fn line(&self, line: &str, out: &mut dyn ScheduleOutput) -> Result<(), ScheduleError> {
        let event = serde_json::from_str::<Value>(line).unwrap_or_default();
        if event["failed_part"] == "loads" {
            self.update(|state| {
                if let Some(run) = state.run_in_progress.as_mut() {
                    run.loads_failed = true;
                }
            })?;
        }
        let run_id = event["run_id"].as_str().map(str::to_owned);
        let started = run_id.filter(|_| event["type"] == "run_started");
        if let Some(run_id) = started {
            self.update(|state| {
                let Some(run) = state.run_in_progress.as_mut() else {
                    return;
                };
                run.run_id = Some(run_id.clone());
                // The tables the run was started for carry its `run_id` (MG-REQ-0740.1).
                for decision in state.decisions.values_mut() {
                    if let TableDecision::Ran { at, run_id: id, .. } = decision
                        && *at == run.started_at
                    {
                        *id = Some(run_id.clone());
                    }
                }
            })?;
        }
        if self.json {
            out.event(line);
        }
        Ok(())
    }

    /// Records the end of the child with `code`: a retry planned, or the count of failed runs
    /// (MG-REQ-0736, MG-REQ-0737.1).
    pub(super) fn ended(
        &self,
        code: Option<i32>,
        out: &mut dyn ScheduleOutput,
    ) -> Result<(), ScheduleError> {
        let now = self.ports.clock.now();
        let random = self.ports.random;
        let (lines, _) = self.update(|state| outcome::ended(state, code, now, random))?;
        for line in &lines {
            out.decision(line);
        }
        Ok(())
    }
}
