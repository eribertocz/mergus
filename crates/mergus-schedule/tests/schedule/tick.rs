//! MG-REQ-0735 and MG-REQ-0748.3: what one tick decides.

use mergus_contracts::Text;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use mergus_load::SourceCheck;
use mergus_ports::Timestamp;
use mergus_project::{Schedule, Trigger, TriggerKind};
use mergus_publish::{FreshTable, Judged};
use mergus_schedule::{Decision, ScheduleState, Tick, due_checks, tick};

use super::world::cron;

const MINUTE: i128 = 60_000_000_000;
/// 2027-01-15T08:00:00Z, a Friday.
const T: i128 = 1_800_000_000_000_000_000;

#[cfg(test)]
fn minute(count: i128) -> Timestamp {
    Timestamp::from_unix_nanos(T + count * MINUTE)
}

#[cfg(test)]
fn schedule(triggers: Vec<Trigger>) -> Schedule {
    Schedule {
        time_zone: jiff::tz::TimeZone::UTC,
        time_zone_name: "UTC".to_owned(),
        pause_after: 3,
        triggers,
    }
}

#[cfg(test)]
fn source(name: &str, source: &str, minutes: u64) -> Trigger {
    Trigger {
        name: name.to_owned(),
        load: None,
        kind: TriggerKind::Source {
            source: source.to_owned(),
            every: Duration::from_secs(minutes * 60),
        },
    }
}

#[cfg(test)]
fn table(model: &str, due: bool) -> (FreshTable, Judged) {
    (
        FreshTable {
            model: model.to_owned(),
            table: format!("gold.sales.{model}"),
            fresh_text: "6h".to_owned(),
            fresh: Duration::from_secs(6 * 3600),
            raw: Arc::new(BTreeSet::from([("erp".to_owned(), model.to_owned())])),
            readers: Arc::default(),
            owner: None,
        },
        Judged {
            checked_at: Some(minute(0)),
            age: Some(Duration::ZERO),
            due_at: Some(minute(0)),
            due,
            breach: false,
        },
    )
}

#[cfg(test)]
/// One tick on `state`, each `source` trigger due checked with `found`.
fn run(state: &mut ScheduleState, at: &Tick<'_>, found: &SourceCheck) -> Decision {
    let checks: BTreeMap<String, SourceCheck> = due_checks(state, at.schedule, at.now)
        .into_iter()
        .map(|(name, _, _)| (name, found.clone()))
        .collect();
    tick(state, at, &checks)
}

// size: one pending run across four ticks, checked tick by tick
#[test]
fn mg_req_0735_triggers_coalesce() {
    let schedule = schedule(vec![
        cron("hourly", "0 * * * *"),
        source("new_orders", "orders", 5),
    ]);
    let fresh = vec![table("orders", true), table("items", false)];
    let mut state = ScheduleState::default();
    let fired = SourceCheck::Fired(Vec::new());
    // A busy tick at 08:00: the cron, the source and the due table join one pending run.
    let busy = Tick {
        now: minute(0),
        schedule: &schedule,
        fresh: &fresh,
        busy: true,
        leased: false,
        gold: &[],
    };
    assert_eq!(run(&mut state, &busy, &fired).start, None);
    let pending = state.pending.clone().unwrap();
    assert_eq!(pending.since, minute(0));
    assert_eq!(
        pending.reasons,
        [
            "trigger `hourly` fired at its time",
            "trigger `new_orders` found new data in source `orders`",
            "`orders` is due: fresh `6h`",
        ]
    );
    // A cron reason has no selection: the run is the whole environment.
    assert_eq!(pending.selections, None);
    // Still busy a minute later: the source waits for its `every`, no second pending run.
    let later = Tick {
        now: minute(1),
        ..busy
    };
    assert_eq!(run(&mut state, &later, &fired).start, None);
    assert_eq!(state.pending.as_ref().unwrap().reasons.len(), 3);
    // The first tick with nothing in the way starts the pending run once.
    let free = Tick {
        now: minute(2),
        busy: false,
        leased: false,
        gold: &[],
        ..later
    };
    let (reasons, selection) = run(&mut state, &free, &fired).start.unwrap();
    assert_eq!(reasons.len(), 3);
    assert_eq!(reasons[2], "`orders` is due: fresh `6h`");
    assert!(selection.is_empty());
    assert_eq!(state.pending, None);
    // While that run is in progress, the table that stays due joins a new pending run.
    let running = Tick {
        now: minute(3),
        busy: true,
        leased: false,
        gold: &[],
        ..free
    };
    assert_eq!(run(&mut state, &running, &fired).start, None);
    let pending = state.pending.clone().unwrap();
    assert_eq!(pending.reasons, ["`orders` is due: fresh `6h`"]);
    assert_eq!(pending.selections, Some(["+orders".to_owned()].into()));
    // The pending run starts once the run ended (the table's run may have failed).
    let after = Tick {
        now: minute(4),
        busy: false,
        leased: false,
        gold: &[],
        ..running
    };
    let (reasons, selection) = run(&mut state, &after, &SourceCheck::Quiet).start.unwrap();
    assert_eq!(reasons, ["`orders` is due: fresh `6h`"]);
    assert_eq!(selection, ["+orders"]);
}

#[test]
fn mg_req_0735_selections_are_united() {
    let schedule = schedule(vec![source("new_orders", "orders", 5)]);
    let fresh = vec![table("orders", true)];
    let mut state = ScheduleState {
        paused: true,
        loads_paused: true,
        ..ScheduleState::default()
    };
    let fired = SourceCheck::Fired(Vec::new());
    // Paused: reasons wait in the pending run.
    let paused = Tick {
        now: minute(0),
        schedule: &schedule,
        fresh: &fresh,
        busy: false,
        leased: false,
        gold: &[],
    };
    assert_eq!(run(&mut state, &paused, &fired).start, None);
    // The `source` trigger waits for its `every` before the next check.
    assert!(due_checks(&state, &schedule, minute(1)).is_empty());
    assert_eq!(due_checks(&state, &schedule, minute(5)).len(), 1);
    (state.paused, state.loads_paused) = (false, false);
    let resumed = Tick {
        now: minute(1),
        ..paused
    };
    let (reasons, selection) = run(&mut state, &resumed, &fired).start.unwrap();
    assert_eq!(reasons.len(), 2);
    assert_eq!(selection, ["+orders", "source:orders+"]);
    assert_eq!(
        state.triggers["new_orders"].last_checked_at,
        Some(minute(0))
    );
}

#[test]
fn mg_req_0748_cron_times_since_the_previous_tick_fire_once() {
    let schedule = schedule(vec![cron("ten", "*/10 * * * *")]);
    let mut state = ScheduleState::default();
    let quiet = SourceCheck::Quiet;
    let at = |now| Tick {
        now,
        schedule: &schedule,
        fresh: &[],
        busy: false,
        leased: false,
        gold: &[],
    };
    // 08:05: no match.
    assert_eq!(run(&mut state, &at(minute(5)), &quiet).start, None);
    // The next tick is at 08:35: 08:10, 08:20 and 08:30 were missed, and fire once.
    let (reasons, _) = run(&mut state, &at(minute(35)), &quiet).start.unwrap();
    assert_eq!(reasons, ["trigger `ten` fired at its time"]);
    // The same minute again fires nothing.
    assert_eq!(run(&mut state, &at(minute(35)), &quiet).start, None);
    // A failed source check fires nothing and prints one line.
    let failing = schedule_with_source();
    let decision = run(
        &mut ScheduleState::default(),
        &Tick {
            now: minute(40),
            schedule: &failing,
            fresh: &[],
            busy: false,
            leased: false,
            gold: &[],
        },
        &SourceCheck::Failed(Text::verbatim("refused")),
    );
    assert_eq!(decision.start, None);
    assert_eq!(decision.lines.len(), 1);
    assert!(
        decision.lines[0].to_string().contains("refused"),
        "{:?}",
        decision.lines
    );
}

#[cfg(test)]
fn schedule_with_source() -> Schedule {
    schedule(vec![source("drops", "files", 15)])
}
