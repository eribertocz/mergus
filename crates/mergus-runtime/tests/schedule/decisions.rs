//! MG-REQ-0749.1 and MG-REQ-0740.1: the last decision about each gold table that the
//! scheduler records, which `why` shows.

use std::collections::{BTreeMap, BTreeSet};

use mergus_ports::Timestamp;
use mergus_project::Schedule;
use mergus_runtime::{HeldBy, ScheduleState, ScheduledTable, TableDecision, Tick, tick};
use mergus_sim::SimFileSystem;

use super::driver::files;
use super::safety::{ends, schedule};
use super::world::{World, cron, source};

/// 2027-01-15T08:01:00Z, the first tick of the scheduler of the tests.
const FIRST_TICK: i128 = 1_800_000_060_000_000_000;
/// Nanoseconds per minute.
const MINUTE: i128 = 60_000_000_000;

#[cfg(test)]
fn table(model: &str, source: &str) -> ScheduledTable {
    ScheduledTable {
        model: model.to_owned(),
        sources: BTreeSet::from([source.to_owned()]),
    }
}

#[test]
fn mg_req_0740_scheduler_records_decisions() {
    // The scheduler itself records `ran` once the run started, with its `run_id` once seen,
    // and keeps it while nothing new is decided.
    let fs = SimFileSystem::new();
    let world = World {
        triggers: vec![cron("morning", "1 8 * * *"), source("web_drops", "web", 5)],
        gold: vec![table("orders", "erp"), table("kpi", "web")],
        ..World::default()
    };
    let (_, _, spawned) = schedule(&fs, world, vec![ends("d1", 0)], 4);
    assert_eq!(spawned.len(), 1);
    let state = files().read(&fs).unwrap();
    let ran = TableDecision::Ran {
        at: Timestamp::from_unix_nanos(FIRST_TICK),
        reasons: vec!["trigger `morning` fired at its time".to_owned()],
        run_id: Some("d1".to_owned()),
    };
    assert_eq!(state.decisions.get("orders"), Some(&ran));
    assert_eq!(state.decisions.get("kpi"), Some(&ran));
}

#[test]
fn mg_req_0740_waiting_tables_name_their_next_time_and_what_holds_them() {
    let schedule = Schedule {
        time_zone: jiff::tz::TimeZone::UTC,
        time_zone_name: "UTC".to_owned(),
        pause_after: 3,
        triggers: vec![cron("nine", "0 9 * * *"), source("erp_drops", "erp", 5)],
    };
    let gold = [table("orders", "erp"), table("kpi", "web")];
    let now = Timestamp::from_unix_nanos(FIRST_TICK);
    let input = Tick {
        now,
        schedule: &schedule,
        fresh: &[],
        busy: false,
        leased: false,
        gold: &gold,
    };
    let mut state = ScheduleState {
        paused: true,
        last_tick: Some(Timestamp::from_unix_nanos(FIRST_TICK - MINUTE)),
        ..ScheduleState::default()
    };
    // Nothing wanted: each table waits for the next time of its triggers. `orders` is reached
    // by the cron and by the source trigger, checked now; `kpi` by the cron alone.
    tick(&mut state, &input, &BTreeMap::new());
    let nine = Timestamp::from_unix_nanos(FIRST_TICK + 59 * MINUTE);
    let waiting = |due_at, held_by| TableDecision::Waiting {
        at: now,
        due_at: Some(due_at),
        held_by,
    };
    assert_eq!(state.decisions.get("kpi"), Some(&waiting(nine, None)));
    assert_eq!(state.decisions.get("orders"), Some(&waiting(now, None)));
    // A run pending while the schedule is paused: the tables it reaches are held by the pause.
    state.add_pending(now, "manual reason", Some("source:web+"));
    let later = Tick {
        now: Timestamp::from_unix_nanos(FIRST_TICK + MINUTE),
        ..input
    };
    tick(&mut state, &later, &BTreeMap::new());
    let held = TableDecision::Waiting {
        at: later.now,
        due_at: Some(nine),
        held_by: Some(HeldBy::Pause),
    };
    assert_eq!(state.decisions.get("kpi"), Some(&held));
}
