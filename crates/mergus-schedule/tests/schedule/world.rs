//! A world of the scheduler that the tests set up: a schedule, fresh tables, source checks, a
//! lease and live runs, each changed between ticks.

use mergus_contracts::Text;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Mutex;

use mergus_catalog::Lease;
use mergus_load::{ListedFile, SourceCheck};
use mergus_ports::Timestamp;
use mergus_project::{Cron, Schedule, Trigger, TriggerKind};
use mergus_publish::{FreshTable, Judged};
use mergus_schedule::{ScheduleWorld, ScheduledTable};

/// What one tick of the world sees and records.
#[derive(Default)]
pub struct World {
    pub triggers: Vec<Trigger>,
    pub fresh: Vec<(FreshTable, Judged)>,
    pub sources: Mutex<Vec<SourceCheck>>,
    pub lease: Option<Lease>,
    pub alive: BTreeSet<String>,
    /// The tick from which none of `alive` is so any more.
    pub all_ended_at: Option<usize>,
    /// Called at each tick, with its number from 1.
    pub on_tick: Option<Box<dyn Fn(usize)>>,
    /// Called at each source check, while it runs.
    pub on_check: Option<Box<dyn Fn()>>,
    pub ticks: RefCell<usize>,
    pub breaches: RefCell<Vec<(Vec<String>, Vec<String>)>>,
    /// `[schedule] pause_after`; 3 when `None`.
    pub pause_after: Option<u32>,
    /// The gold tables of the project.
    pub gold: Vec<ScheduledTable>,
    /// The `run_id` of each brake recorded.
    pub brakes: RefCell<Vec<Option<String>>>,
}

#[cfg(test)]
/// A cron trigger.
pub fn cron(name: &str, expression: &str) -> Trigger {
    Trigger {
        name: name.to_owned(),
        load: None,
        kind: TriggerKind::Cron(Cron::parse(expression).unwrap()),
    }
}

#[cfg(test)]
/// A source trigger on `source`, checked every `minutes`.
pub fn source(name: &str, source: &str, minutes: u64) -> Trigger {
    Trigger {
        name: name.to_owned(),
        load: None,
        kind: TriggerKind::Source {
            source: source.to_owned(),
            every: std::time::Duration::from_secs(minutes * 60),
        },
    }
}

#[cfg(test)]
impl ScheduleWorld for World {
    fn schedule(&self) -> Result<Schedule, Text> {
        let tick = {
            let mut ticks = self.ticks.borrow_mut();
            *ticks += 1;
            *ticks
        };
        if let Some(on_tick) = &self.on_tick {
            on_tick(tick);
        }
        Ok(Schedule {
            time_zone: jiff::tz::TimeZone::UTC,
            time_zone_name: "UTC".to_owned(),
            pause_after: self.pause_after.unwrap_or(3),
            triggers: self.triggers.clone(),
        })
    }

    fn freshness(&self, _now: Timestamp) -> Result<Vec<(FreshTable, Judged)>, Text> {
        Ok(self.fresh.clone())
    }

    fn record_breaches(&self, breached: &[&FreshTable], fresh: &[&FreshTable]) -> Result<(), Text> {
        let names =
            |tables: &[&FreshTable]| tables.iter().map(|table| table.table.clone()).collect();
        self.breaches
            .borrow_mut()
            .push((names(breached), names(fresh)));
        Ok(())
    }

    fn record_brake(&self, run_id: Option<&str>) -> Result<(), Text> {
        self.brakes.borrow_mut().push(run_id.map(str::to_owned));
        Ok(())
    }

    fn check_source(&self, _source: &str, _previous: &[ListedFile]) -> SourceCheck {
        if let Some(on_check) = &self.on_check {
            on_check();
        }
        let mut sources = self.sources.lock().unwrap();
        if sources.is_empty() {
            SourceCheck::Quiet
        } else {
            sources.remove(0)
        }
    }

    fn live_lease(&self, _now: Timestamp) -> Option<Lease> {
        self.lease.clone()
    }

    fn gold_tables(&self) -> Result<Vec<ScheduledTable>, Text> {
        Ok(self.gold.clone())
    }

    fn run_alive(&self, run_id: &str) -> bool {
        let ended = self.all_ended_at;
        ended.is_none_or(|tick| *self.ticks.borrow() < tick) && self.alive.contains(run_id)
    }
}
