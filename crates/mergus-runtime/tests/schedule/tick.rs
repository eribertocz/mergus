//! MG-REQ-0735 and MG-REQ-0748.3: what one tick decides.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use mergus_ports::Timestamp;
use mergus_project::{Schedule, Trigger, TriggerKind};
use mergus_runtime::{FreshTable, Judged, ScheduleState, SourceCheck, Tick, tick};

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
            raw: BTreeSet::from([("erp".to_owned(), model.to_owned())]),
            downstream: BTreeSet::new(),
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

// size: one pending run across four ticks, checked tick by tick
#[test]
fn mg_req_0735_triggers_coalesce() {
    let schedule = schedule(vec![
        cron("hourly", "0 * * * *"),
        source("new_orders", "orders", 5),
    ]);
    let fresh = vec![table("orders", true), table("items", false)];
    let mut state = ScheduleState::default();
    let mut due = BTreeSet::new();
    let mut checks = vec![SourceCheck::Fired(Vec::new())];
    let mut check = |_: &str, _: &[mergus_runtime::ListedFile]| {
        if checks.is_empty() {
            SourceCheck::Quiet
        } else {
            checks.remove(0)
        }
    };
    // A busy tick at 08:00: the cron, the source and the due table join one pending run.
    let busy = Tick {
        now: minute(0),
        schedule: &schedule,
        fresh: &fresh,
        busy: true,
    };
    let decision = tick(&mut state, &busy, &mut check, &mut due);
    assert_eq!(decision.start, None);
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
    // Still busy a minute later: the table that stays due adds nothing, no second pending.
    let later = Tick {
        now: minute(1),
        ..busy
    };
    assert_eq!(tick(&mut state, &later, &mut check, &mut due).start, None);
    assert_eq!(state.pending.as_ref().unwrap().reasons.len(), 3);
    // The first tick with nothing in the way starts the pending run once.
    let free = Tick {
        now: minute(2),
        busy: false,
        ..later
    };
    let decision = tick(&mut state, &free, &mut check, &mut due);
    let (reasons, selection) = decision.start.unwrap();
    assert_eq!(reasons.len(), 3);
    assert!(selection.is_empty());
    assert_eq!(state.pending, None);
    assert_eq!(
        tick(
            &mut state,
            &Tick {
                now: minute(3),
                ..free
            },
            &mut check,
            &mut due
        )
        .start,
        None
    );
}

#[test]
fn mg_req_0735_selections_are_united() {
    let schedule = schedule(vec![source("new_orders", "orders", 5)]);
    let fresh = vec![table("orders", true)];
    let mut state = ScheduleState {
        paused: true,
        ..ScheduleState::default()
    };
    let mut due = BTreeSet::new();
    let mut check = |_: &str, _: &[mergus_runtime::ListedFile]| SourceCheck::Fired(Vec::new());
    // Paused: reasons wait in the pending run.
    let paused = Tick {
        now: minute(0),
        schedule: &schedule,
        fresh: &fresh,
        busy: false,
    };
    assert_eq!(tick(&mut state, &paused, &mut check, &mut due).start, None);
    // The `source` trigger waits for its `every` before the next check.
    state.paused = false;
    let resumed = Tick {
        now: minute(1),
        ..paused
    };
    let (reasons, selection) = tick(&mut state, &resumed, &mut check, &mut due)
        .start
        .unwrap();
    assert_eq!(reasons.len(), 2);
    assert_eq!(selection, ["+orders", "source:orders+"]);
    assert_eq!(
        state.triggers["new_orders"].last_checked_at,
        Some(minute(0))
    );
    let _ = BTreeMap::<(), ()>::new();
}

#[test]
fn mg_req_0748_cron_times_since_the_previous_tick_fire_once() {
    let schedule = schedule(vec![cron("ten", "*/10 * * * *")]);
    let mut state = ScheduleState::default();
    let mut due = BTreeSet::new();
    let mut check = |_: &str, _: &[mergus_runtime::ListedFile]| SourceCheck::Quiet;
    let at = |now| Tick {
        now,
        schedule: &schedule,
        fresh: &[],
        busy: false,
    };
    // 08:05: no match.
    assert_eq!(
        tick(&mut state, &at(minute(5)), &mut check, &mut due).start,
        None
    );
    // The next tick is at 08:35: 08:10, 08:20 and 08:30 were missed, and fire once.
    let (reasons, _) = tick(&mut state, &at(minute(35)), &mut check, &mut due)
        .start
        .unwrap();
    assert_eq!(reasons, ["trigger `ten` fired at its time"]);
    // The same minute again fires nothing.
    assert_eq!(
        tick(&mut state, &at(minute(35)), &mut check, &mut due).start,
        None
    );
    // A failed source check fires nothing and prints one line.
    let failing = schedule_with_source();
    let mut fail =
        |_: &str, _: &[mergus_runtime::ListedFile]| SourceCheck::Failed("refused".to_owned());
    let decision = tick(
        &mut ScheduleState::default(),
        &Tick {
            now: minute(40),
            schedule: &failing,
            fresh: &[],
            busy: false,
        },
        &mut fail,
        &mut due,
    );
    assert_eq!(decision.start, None);
    assert_eq!(decision.lines.len(), 1);
    assert!(
        decision.lines[0].contains("refused"),
        "{:?}",
        decision.lines
    );
}

#[cfg(test)]
fn schedule_with_source() -> Schedule {
    schedule(vec![source("drops", "files", 15)])
}
