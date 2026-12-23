//! MG-REQ-0749.1 and MG-REQ-0740.1: the last decision about each gold table that the
//! scheduler records, which `why` shows.

use std::collections::{BTreeMap, BTreeSet};

use mergus_ops::{EarlierRun, NewestRun, RunStep};
use mergus_ports::Timestamp;
use mergus_project::Schedule;
use mergus_schedule::{
    HeldBy, ScheduleState, ScheduledTable, TableDecision, Tick, WhyFacts, WhyRun, tick,
    why_document,
};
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

#[cfg(test)]
/// The changed inputs `why` shows for `kpi`, ran by `run`.
fn changed(run: &NewestRun) -> serde_json::Value {
    let inputs = ["stg_orders", "raw.erp__orders", "raw.erp__items"].map(str::to_owned);
    let report = serde_json::json!({"models": [{"model": "kpi", "action": "full"}]});
    let facts = WhyFacts {
        environment: "prod",
        model: "kpi",
        inputs: &inputs,
        state: None,
        run: Some(WhyRun {
            run,
            report: Some(&report),
        }),
        fresh: None,
        sources: Vec::new(),
        data_as_of: None,
    };
    why_document(&facts).unwrap().value()["changed_inputs"].clone()
}

#[test]
fn mg_req_0740_changed_inputs_of_a_ran_model() {
    let step = |step_id: &str| RunStep {
        step_id: step_id.to_owned(),
        status: "succeeded".to_owned(),
    };
    let mut run = NewestRun {
        run_id: "r2".to_owned(),
        command: "run".to_owned(),
        status: "succeeded".to_owned(),
        started_at: Timestamp::from_unix_nanos(FIRST_TICK),
        steps: BTreeMap::from([
            ("kpi".to_owned(), step("k2")),
            ("stg_orders".to_owned(), step("s1")),
        ]),
        earlier: None,
        loaded: BTreeSet::new(),
    };
    // No earlier run computed the model: every input.
    assert_eq!(
        changed(&run),
        serde_json::json!(["raw.erp__items", "raw.erp__orders", "stg_orders"])
    );
    // Since the earlier run: `orders` was loaded with rows (the ops tables leave out loads of
    // 0 rows), `stg_orders` kept its fingerprint.
    run.earlier = Some(EarlierRun {
        run_id: "r1".to_owned(),
        steps: BTreeMap::from([("stg_orders".to_owned(), "s1".to_owned())]),
    });
    run.loaded = BTreeSet::from([("erp".to_owned(), "orders".to_owned())]);
    assert_eq!(changed(&run), serde_json::json!(["raw.erp__orders"]));
    // Names are compared in one case, as the project lowercases them.
    run.loaded = BTreeSet::from([("ERP".to_owned(), "Orders".to_owned())]);
    assert_eq!(changed(&run), serde_json::json!(["raw.erp__orders"]));
    // A new fingerprint of a model input is a change.
    run.steps.insert("stg_orders".to_owned(), step("s2"));
    assert_eq!(
        changed(&run),
        serde_json::json!(["raw.erp__orders", "stg_orders"])
    );
}
