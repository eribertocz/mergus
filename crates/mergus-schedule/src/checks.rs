//! The checks of a tick that write to the ops database (MG-REQ-0748.7): the freshness
//! breaches (MG-REQ-0732.1) and the emergency brake (MG-REQ-0737).

use mergus_ports::Timestamp;
use mergus_project::Schedule;
use mergus_publish::{FreshTable, Judged};

use super::decision::ScheduledTable;
use super::driver::{ScheduleOutput, Scheduler};
use super::{ScheduleError, outcome};

impl Scheduler<'_> {
    /// Each gold table with `fresh`, judged at `now`; none, with a line, when they cannot be
    /// read.
    pub(super) fn fresh(
        &self,
        now: Timestamp,
        out: &mut dyn ScheduleOutput,
    ) -> Vec<(FreshTable, Judged)> {
        self.world.freshness(now).unwrap_or_else(|message| {
            out.decision(&format!(
                "the freshness of the gold tables cannot be read: {message}"
            ));
            Vec::new()
        })
    }

    /// The gold tables of the project; none, with a line, when they cannot be read.
    pub(super) fn gold(&self, out: &mut dyn ScheduleOutput) -> Vec<ScheduledTable> {
        self.world.gold_tables().unwrap_or_else(|message| {
            out.decision(&format!("the gold tables cannot be read: {message}"));
            Vec::new()
        })
    }

    /// Pauses the schedule once its consecutive failed runs reach `pause_after`, and records
    /// the brake's incident, tried again at each tick until it is (MG-REQ-0737,
    /// MG-REQ-0748.7).
    pub(super) fn brake(
        &self,
        schedule: &Schedule,
        out: &mut dyn ScheduleOutput,
    ) -> Result<(), ScheduleError> {
        let ((line, unrecorded, run_id), _) = self.update(|state| {
            let line = outcome::brake(state, schedule.pause_after);
            (line, state.brake_unrecorded, state.last_run_id.clone())
        })?;
        if let Some(line) = line {
            out.decision(&line);
        }
        if !unrecorded {
            return Ok(());
        }
        match self.world.record_brake(run_id.as_deref()) {
            Ok(()) => {
                self.update(|state| state.brake_unrecorded = false)?;
            }
            Err(message) => out.decision(&format!(
                "the incident of the emergency brake is recorded at the next tick: {message}"
            )),
        }
        Ok(())
    }

    /// Opens a `freshness_breach` incident for each table of `fresh` in breach and resolves
    /// those out of it (MG-REQ-0732.1); a failure is a line, and the next tick tries again.
    pub(super) fn breaches(&self, fresh: &[(FreshTable, Judged)], out: &mut dyn ScheduleOutput) {
        let breached: Vec<_> = fresh
            .iter()
            .filter(|(_, judged)| judged.breach)
            .map(|(table, _)| table)
            .collect();
        let fresh_again: Vec<_> = fresh
            .iter()
            .filter(|(_, judged)| judged.age.is_some() && !judged.breach)
            .map(|(table, _)| table)
            .collect();
        if let Err(message) = self.world.record_breaches(&breached, &fresh_again) {
            out.decision(&format!(
                "the breaches are checked again at the next tick: {message}"
            ));
        }
    }
}
