//! MG-REQ-0736, MG-REQ-0737 and MG-REQ-0738: retries of transient errors, the emergency
//! brake and no catch-up storm.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use mergus_ports::Timestamp;
use mergus_project::Schedule;
use mergus_schedule::{
    InProgress, Retry, ScheduleState, Scheduler, SchedulerPorts, Signals, Tick, tick,
};
use mergus_sim::{SimChildScript, SimFileSystem, SimRandom, SimSpawner};

use super::driver::{Printed, States, clock, files};
use super::world::{World, cron};

#[cfg(test)]
/// The output of a run whose `run_id` is `run_id`.
pub fn started(run_id: &str) -> String {
    format!("{{\"type\":\"run_started\",\"run_id\":\"{run_id}\"}}\n{{\"type\":\"run_finished\"}}\n")
}

#[cfg(test)]
/// A child that prints `run_started` of `run_id` and ends at once with `code`.
pub fn ends(run_id: &str, code: i32) -> SimChildScript {
    SimChildScript {
        stdout: started(run_id),
        code: Some(code),
        hold: false,
        interrupted_code: Some(7),
    }
}

#[cfg(test)]
/// Runs the scheduler of `world` with `children` until the tick `stop_at`; returns what it
/// printed and the arguments of each run it started.
pub fn schedule(
    states: &States,
    mut world: World,
    children: Vec<SimChildScript>,
    stop_at: usize,
) -> (World, Printed, Vec<Vec<String>>) {
    let clock = clock();
    let spawner = SimSpawner::default();
    for child in children {
        spawner.push(child);
    }
    let signals = Signals::default();
    let stop = signals.interrupt.clone();
    let user = world.on_tick.take();
    world.on_tick = Some(Box::new(move |tick| {
        if let Some(user) = &user {
            user(tick);
        }
        if tick == stop_at {
            stop.cancel();
        }
    }));
    let random = SimRandom::new(11);
    let ports = SchedulerPorts {
        files: &SimFileSystem::new(),
        clock: &clock,
        spawner: &spawner,
        random: &random,
    };
    let scheduler = Scheduler {
        ports,
        world: &world,
        files: files(states),
        root: PathBuf::from("/p"),
        host: "alpha".to_owned(),
        json: false,
        run_options: Vec::new(),
    };
    let mut printed = Printed::default();
    let code = scheduler.run(&signals, &mut printed).unwrap();
    assert_eq!(code, 0);
    let spawned = spawner.spawned().into_iter().map(|c| c.args).collect();
    (world, printed, spawned)
}

#[cfg(test)]
/// The `--retries-left` of each run started.
fn retries(spawned: &[Vec<String>]) -> Vec<String> {
    spawned
        .iter()
        .map(|args| {
            let at = args.iter().position(|arg| arg == "--retries-left").unwrap();
            args[at + 1].clone()
        })
        .collect()
}

// size: one scenario, retried three times, then a permanent error that is not retried
#[test]
fn mg_req_0736_only_transient_errors_retried() {
    let states = Rc::new(States::default());
    // Each tick, the retry planned in the state.
    let planned: Rc<RefCell<Vec<(usize, Retry)>>> = Rc::default();
    let (seen, read) = (Rc::clone(&planned), Rc::clone(&states));
    let world = World {
        // Fires once, at the first tick, 08:01.
        triggers: vec![cron("morning", "1 8 * * *")],
        on_tick: Some(Box::new(move |tick| {
            if let Some(retry) = files(&read).read().unwrap().retry {
                seen.borrow_mut().push((tick, retry));
            }
        })),
        ..World::default()
    };
    // Exit codes 3 and 4 are transient; the last attempt has no retry left.
    let children = vec![ends("r1", 3), ends("r2", 4), ends("r3", 3), ends("r4", 3)];
    let (_, printed, spawned) = schedule(&states, world, children, 14);
    assert_eq!(retries(&spawned), ["3", "2", "1", "0"]);
    assert_eq!(
        spawned[0],
        ["run", "--env", "prod", "--json", "--retries-left", "3"]
    );
    // Each retry keeps the reasons of its run.
    let mut distinct: Vec<Retry> = Vec::new();
    for (_, retry) in planned.borrow().iter() {
        if distinct.last() != Some(retry) {
            distinct.push(retry.clone());
        }
    }
    assert_eq!(distinct.len(), 3, "{distinct:?}");
    let lefts: Vec<u32> = distinct.iter().map(|retry| retry.retries_left).collect();
    assert_eq!(lefts, [2, 1, 0]);
    assert!(
        distinct
            .iter()
            .all(|retry| retry.reasons == ["trigger `morning` fired at its time"])
    );
    // After 1, 2 and 4 minutes, times a factor from 0.8 to 1.2, from the end of the attempt,
    // which ends at most one second after the tick that started it.
    let start = Timestamp::from_unix_nanos(1_800_000_060_000_000_000);
    let mut ended = start;
    for (retry, minutes) in distinct.iter().zip([1u64, 2, 4]) {
        let wait = Duration::from_nanos(
            u64::try_from(retry.at.unix_nanos() - ended.unix_nanos()).unwrap(),
        );
        let base = Duration::from_secs(minutes * 60);
        assert!(wait >= base.mul_f64(0.8), "{wait:?} for {minutes} minutes");
        assert!(
            wait <= base.mul_f64(1.2) + Duration::from_secs(1),
            "{wait:?} for {minutes} minutes"
        );
        // The retry starts at the first tick at or after its time.
        let minute = 60_000_000_000;
        let next = (retry.at.unix_nanos() + minute - 1).div_euclid(minute) * minute;
        ended = Timestamp::from_unix_nanos(next);
    }
    // A run and its retries count as one run, with the exit code of the last one.
    let state = files(&states).read().unwrap();
    assert_eq!(state.failed_runs, 1);
    assert_eq!(state.retry, None);
    assert_eq!(
        printed
            .decisions
            .iter()
            .filter(|line| line.starts_with("retry planned"))
            .count(),
        3,
        "{:?}",
        printed.decisions
    );

    // Any other code is not started again.
    let states = States::default();
    let world = World {
        triggers: vec![cron("morning", "1 8 * * *")],
        ..World::default()
    };
    let (_, _, spawned) = schedule(&states, world, vec![ends("p1", 1)], 8);
    assert_eq!(retries(&spawned), ["3"]);
    let state = files(&states).read().unwrap();
    assert_eq!((state.failed_runs, state.retry), (1, None));
}

// size: one rule: the brake, the count, a crash loop and a manual pause
#[test]
fn mg_req_0737_schedule_pauses_after_failures() {
    let states = States::default();
    let world = World {
        triggers: vec![cron("every_minute", "* * * * *")],
        ..World::default()
    };
    let mut children = vec![ends("f1", 1), ends("f2", 2), ends("f3", 10)];
    children.extend((0..7).map(|_| ends("l", 0)));
    let (world, printed, spawned) = schedule(&states, world, children, 7);
    // Three failed runs pause the models: no fourth run starts, and what fires waits. The loads go
    // on (MG-REQ-0756.4).
    let started: Vec<&str> = spawned.iter().map(|args| args[0].as_str()).collect();
    assert_eq!(started[..3], ["run"; 3], "{:?}", printed.decisions);
    assert!(started.len() > 4, "{:?}", printed.decisions);
    assert!(started[3..].iter().all(|started| *started == "load"));
    let state = files(&states).read().unwrap();
    assert!(state.paused && !state.loads_paused);
    assert!(
        state
            .paused_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("3 consecutive runs whose models failed")),
        "{state:?}"
    );
    assert!(state.pending.is_some());
    // One incident, with the last run's `run_id`.
    assert_eq!(*world.brakes.borrow(), [Some("f3".to_owned())]);
    assert!(!state.brake_unrecorded);

    // Exit code 7 is not a failure, and 0 sets the count to 0.
    let states = States::default();
    let world = World {
        triggers: vec![cron("every_minute", "* * * * *")],
        pause_after: Some(2),
        ..World::default()
    };
    let children = vec![ends("a", 1), ends("b", 7), ends("c", 0), ends("d", 1)];
    let (world, _, spawned) = schedule(&states, world, children, 4);
    assert_eq!(spawned.len(), 4);
    let state = files(&states).read().unwrap();
    assert_eq!((state.paused, state.failed_runs), (false, 1));
    assert!(world.brakes.borrow().is_empty());

    // A crashed run counts as failed at start, so a crash loop trips the brake.
    let states = States::default();
    files(&states)
        .update(|state| {
            state.failed_runs = 2;
            state.last_run_id = Some("crashed".to_owned());
            state.run_in_progress = Some(InProgress {
                pid: 9,
                started_at: Timestamp::from_unix_nanos(0),
                run_id: None,
                reasons: Vec::new(),
                selection: Vec::new(),
                retries_left: 3,
                loads: false,
                loads_failed: false,
            });
        })
        .unwrap();
    let world = World {
        triggers: vec![cron("every_minute", "* * * * *")],
        ..World::default()
    };
    let loads = vec![ends("l1", 0), ends("l2", 0)];
    let (world, _, spawned) = schedule(&states, world, loads, 2);
    assert!(spawned.iter().all(|args| args[0] == "load"), "{spawned:?}");
    assert!(files(&states).read().unwrap().paused);
    assert_eq!(*world.brakes.borrow(), [Some("crashed".to_owned())]);

    // A pause by `schedule pause` is of both halves, and opens no incident.
    let states = States::default();
    let pause = |state: &mut ScheduleState| (state.paused, state.loads_paused) = (true, true);
    files(&states).update(pause).unwrap();
    let world = World {
        triggers: vec![cron("every_minute", "* * * * *")],
        ..World::default()
    };
    let (world, _, spawned) = schedule(&states, world, Vec::new(), 3);
    assert!(spawned.is_empty());
    assert!(world.brakes.borrow().is_empty());
}

#[test]
fn mg_req_0738_single_run_after_downtime() {
    let schedule = Schedule {
        time_zone: jiff::tz::TimeZone::UTC,
        time_zone_name: "UTC".to_owned(),
        pause_after: 3,
        triggers: vec![
            cron("every_five", "*/5 * * * *"),
            cron("hourly", "0 * * * *"),
            cron("yearly", "0 0 1 1 *"),
        ],
    };
    // 2027-01-15T08:01:00Z, after three days down.
    let now = Timestamp::from_unix_nanos(1_800_000_060_000_000_000);
    let down = Timestamp::from_unix_nanos(now.unix_nanos() - 3 * 86_400_000_000_000);
    let input = Tick {
        now,
        schedule: &schedule,
        fresh: &[],
        busy: false,
        leased: false,
        gold: &[],
    };
    let mut state = ScheduleState {
        last_tick: Some(down),
        ..ScheduleState::default()
    };
    let decision = tick(&mut state, &input, &BTreeMap::new());
    // Hundreds of missed times are one firing: one run, each trigger named once.
    let (reasons, selection) = decision.start.unwrap();
    assert_eq!(
        reasons,
        [
            "trigger `every_five` fired at its time",
            "trigger `hourly` fired at its time"
        ]
    );
    assert!(selection.is_empty());
    assert_eq!(state.pending, None);
    // With no state, no past time fires: 08:01 is no time of these triggers.
    let mut empty = ScheduleState::default();
    let decision = tick(&mut empty, &input, &BTreeMap::new());
    assert_eq!(decision.start, None);
}
