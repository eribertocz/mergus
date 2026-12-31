//! MG-REQ-0749: the schedule state survives a restart.

use std::collections::BTreeSet;
use std::path::PathBuf;

use mergus_load::ListedFile;
use mergus_schedule::{
    InProgress, Retry, ScheduleState, Scheduler, SchedulerPorts, Signals, StateStore as _,
    TriggerState,
};
use mergus_sim::{SimFileSystem, SimRandom, SimSpawner};

use super::driver::{Printed, States, clock, files};
use super::world::World;

#[cfg(test)]
fn restart(states: &States, world: &World) -> Printed {
    let clock = clock();
    let spawner = SimSpawner::default();
    let scheduler = Scheduler {
        ports: SchedulerPorts {
            files: &SimFileSystem::new(),
            clock: &clock,
            spawner: &spawner,
            random: &SimRandom::new(1),
        },
        world,
        files: files(states),
        root: PathBuf::from("/p"),
        host: "alpha".to_owned(),
        json: false,
        run_options: Vec::new(),
    };
    let signals = Signals::default();
    signals.interrupt.cancel();
    let mut printed = Printed::default();
    assert_eq!(scheduler.run(&signals, &mut printed).unwrap(), 0);
    printed
}

#[cfg(test)]
fn in_progress(run_id: Option<&str>) -> InProgress {
    InProgress {
        pid: 12,
        started_at: mergus_ports::Timestamp::from_unix_nanos(5_000_000),
        run_id: run_id.map(str::to_owned),
        reasons: vec!["`orders` is due: fresh `6h`".to_owned()],
        selection: vec!["+orders".to_owned()],
        retries_left: 2,
        loads: false,
        loads_failed: false,
    }
}

// size: one state across three restarts, each case of MG-REQ-0749.3
#[test]
fn mg_req_0749_schedule_state_survives_restart() {
    let states = States::default();
    let mut state = ScheduleState {
        paused: true,
        paused_reason: Some("maintenance".to_owned()),
        failed_runs: 1,
        run_in_progress: Some(in_progress(None)),
        retry: Some(Retry {
            at: mergus_ports::Timestamp::from_unix_nanos(3_000_000),
            retries_left: 1,
            reasons: vec!["r".to_owned()],
            selection: vec!["+orders".to_owned()],
        }),
        last_run_id: Some("before".to_owned()),
        brake_unrecorded: true,
        ..ScheduleState::default()
    };
    state.triggers.insert(
        "drops".to_owned(),
        TriggerState {
            last_fired_at: Some(mergus_ports::Timestamp::from_unix_nanos(1_000_000)),
            last_checked_at: None,
            files: vec![ListedFile {
                path: "drops/a.csv".to_owned(),
                size: 10,
                modified: "2027-01-15T07:00:00.000Z".to_owned(),
            }],
        },
    );
    state.add_pending(
        mergus_ports::Timestamp::from_unix_nanos(2_000_000),
        "r",
        Some("+orders"),
    );
    files(&states)
        .update(|stored| *stored = state.clone())
        .unwrap();
    // Every member is kept.
    assert_eq!(files(&states).read().unwrap(), state);
    // A run in progress with no `run_id` counts as one failed run at start.
    let world = World::default();
    restart(&states, &world);
    let restarted = files(&states).read().unwrap();
    assert_eq!(restarted.failed_runs, 2);
    assert_eq!(restarted.run_in_progress, None);
    assert!(restarted.paused);
    assert_eq!(restarted.triggers, state.triggers);
    assert_eq!(restarted.pending, state.pending);
    // A run whose lock is free is not alive: one more failure.
    files(&states)
        .update(|stored| stored.run_in_progress = Some(in_progress(Some("dead"))))
        .unwrap();
    restart(&states, &world);
    let crashed = files(&states).read().unwrap();
    assert_eq!(crashed.failed_runs, 3);
    // Its `run_id` is the last run's, which the brake's incident carries (MG-REQ-0737.2).
    assert_eq!(crashed.last_run_id.as_deref(), Some("dead"));
    // One still alive is the run in progress, and its result is not counted.
    files(&states)
        .update(|stored| stored.run_in_progress = Some(in_progress(Some("live"))))
        .unwrap();
    let alive = World {
        alive: BTreeSet::from(["live".to_owned()]),
        ..World::default()
    };
    restart(&states, &alive);
    let kept = files(&states).read().unwrap();
    assert_eq!(kept.failed_runs, 3);
    assert_eq!(kept.run_in_progress, Some(in_progress(Some("live"))));
}

#[test]
fn mg_req_0749_an_unreadable_state_is_set_aside() {
    let states = States::default();
    states.put("prod", "{not json");
    let printed = restart(&states, &World::default());
    assert!(
        printed
            .decisions
            .iter()
            .any(|line| line.contains(".broken")),
        "{:?}",
        printed.decisions
    );
    assert_eq!(
        states.read("prod.broken").unwrap().as_deref(),
        Some("{not json")
    );
    assert_eq!(files(&states).read().unwrap(), ScheduleState::default());
}
