//! MG-REQ-0748: the schedule process.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use mergus_contracts::Text;
use mergus_ops::Changed;
use mergus_ports::{FileSystem, Timestamp};
use mergus_publish::{FreshTable, Judged};
use mergus_schedule::{
    SCHEDULER_RUNNING, ScheduleError, ScheduleFiles, ScheduleOutput, Scheduler, SchedulerPorts,
    Signals, StateStore,
};
use mergus_sim::{ClockFaults, SimChildScript, SimClock, SimFileSystem, SimRandom, SimSpawner};

use super::world::{World, cron, source};

/// 2027-01-15T08:00:30Z.
const T: i128 = 1_800_000_030_000_000_000;

#[derive(Default)]
pub struct Printed {
    pub decisions: Vec<String>,
    pub events: Vec<String>,
}

#[cfg(test)]
impl ScheduleOutput for Printed {
    fn decision(&mut self, line: &Text) {
        self.decisions.push(line.to_string());
    }

    fn event(&mut self, line: &str) {
        self.events.push(line.to_owned());
    }
}

#[cfg(test)]
pub fn clock() -> SimClock {
    SimClock::new(3, Timestamp::from_unix_nanos(T), ClockFaults::default())
}

#[cfg(test)]
pub fn files(states: &States) -> ScheduleFiles<'_> {
    ScheduleFiles::new(Path::new("/work"), "prod", states)
}

/// The state of each schedule, in memory: that of an environment that was broken is that of
/// `<environment>.broken`.
#[cfg(test)]
#[derive(Default)]
pub struct States(RefCell<BTreeMap<String, String>>);

#[cfg(test)]
impl States {
    pub fn put(&self, environment: &str, state: &str) {
        let mut states = self.0.borrow_mut();
        states.insert(environment.to_owned(), state.to_owned());
    }
}

#[cfg(test)]
impl StateStore for States {
    fn read(&self, environment: &str) -> Result<Option<String>, Text> {
        Ok(self.0.borrow().get(environment).cloned())
    }

    fn update(
        &self,
        environment: &str,
        change: &mut dyn FnMut(Option<&str>) -> Changed,
    ) -> Result<(), Text> {
        let former = self.read(environment)?;
        let changed = change(former.as_deref());
        if let (true, Some(former)) = (changed.broken, former) {
            self.put(&format!("{environment}.broken"), &former);
        }
        self.put(environment, &changed.state);
        Ok(())
    }
}

const STARTED: &str = "{\"type\":\"run_started\",\"run_id\":\"0af7651916cd43dd8448eb211c80319c\"}\n{\"type\":\"run_finished\"}\n";

#[cfg(test)]
pub fn scheduler<'a>(
    ports: SchedulerPorts<'a>,
    (world, states): (&'a World, &'a States),
    json: bool,
) -> Scheduler<'a> {
    Scheduler {
        ports,
        world,
        files: files(states),
        root: PathBuf::from("/p"),
        host: "alpha".to_owned(),
        json,
        run_options: Vec::new(),
    }
}

// size: one scheduler run over four ticks, checked tick by tick
#[test]
fn mg_req_0748_schedule_ticks_and_starts_one_run() {
    let (fs, states) = (SimFileSystem::new(), States::default());
    let clock = clock();
    let spawner = Rc::new(SimSpawner::default());
    spawner.push(SimChildScript {
        stdout: STARTED.to_owned(),
        code: Some(0),
        hold: true,
        interrupted_code: Some(7),
    });
    let signals = Signals::default();
    let (release, stop) = (Rc::clone(&spawner), signals.interrupt.clone());
    let world = World {
        triggers: vec![cron("every_minute", "* * * * *")],
        on_tick: Some(Box::new(move |tick| {
            // The first run is held over three ticks, then ends; Ctrl-C after it.
            if tick == 4 {
                release.release(0, Some(0));
                stop.cancel();
            }
        })),
        ..World::default()
    };
    let ports = SchedulerPorts {
        files: &fs,
        clock: &clock,
        spawner: &*spawner,
        random: &SimRandom::new(1),
    };
    let mut printed = Printed::default();
    let code = scheduler(ports, (&world, &states), true)
        .run(&signals, &mut printed)
        .unwrap();
    assert_eq!(code, 0);
    // One run at a time: ticks 2 to 4 found it running.
    let spawned = spawner.spawned();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].program, "/usr/bin/mergus");
    assert_eq!(
        spawned[0].args,
        ["run", "--env", "prod", "--json", "--retries-left", "3"]
    );
    assert_eq!(spawned[0].current_dir.as_deref(), Some(Path::new("/p")));
    // With `--json`, the run's own event stream, and no event of the scheduler.
    assert_eq!(
        printed.events,
        STARTED.lines().map(str::to_owned).collect::<Vec<_>>()
    );
    let state = files(&states).read().unwrap();
    assert_eq!(state.run_in_progress, None);
    assert_eq!(state.failed_runs, 0);
    let pending = state.pending.unwrap();
    assert_eq!(
        pending.reasons,
        ["trigger `every_minute` fired at its time"]
    );
    // The first tick is at second 0 of the next minute.
    assert_eq!(*world.ticks.borrow(), 4);
    assert!(
        printed
            .decisions
            .iter()
            .any(|line| line.starts_with("run started (the whole environment)")),
        "{:?}",
        printed.decisions
    );
    assert!(
        printed
            .decisions
            .contains(&"run ended with exit code 0".to_owned())
    );
}

#[test]
fn mg_req_0750_pause_while_a_source_is_checked() {
    let states = Rc::new(States::default());
    let clock = clock();
    let spawner = SimSpawner::default();
    let signals = Signals::default();
    let stop = signals.interrupt.clone();
    let paused = Rc::new(std::cell::Cell::new(None));
    let (pausing, seen) = (Rc::clone(&states), Rc::clone(&paused));
    let world = World {
        triggers: vec![source("new_orders", "orders", 5)],
        // A source check can take long: `pause` does not wait for it (MG-REQ-0750.2).
        on_check: Some(Box::new(move || {
            let changed = files(&pausing).update(|state| {
                state.paused = true;
            });
            seen.set(Some(changed.is_ok()));
        })),
        on_tick: Some(Box::new(move |tick| {
            if tick == 2 {
                stop.cancel();
            }
        })),
        ..World::default()
    };
    let ports = SchedulerPorts {
        files: &SimFileSystem::new(),
        clock: &clock,
        spawner: &spawner,
        random: &SimRandom::new(1),
    };
    let code = scheduler(ports, (&world, &states), false)
        .run(&signals, &mut Printed::default())
        .unwrap();
    assert_eq!(code, 0);
    assert_eq!(paused.get(), Some(true));
    assert!(files(&states).read().unwrap().paused);
    assert!(spawner.spawned().is_empty());
}

#[test]
fn mg_req_0748_one_scheduler_per_environment() {
    let (fs, states) = (SimFileSystem::new(), States::default());
    let clock = clock();
    let spawner = SimSpawner::default();
    fs.create_dir_all(&files(&states).dir).unwrap();
    let held = fs.lock(&files(&states).scheduler_lock()).unwrap().unwrap();
    fs.write(&files(&states).scheduler_lock(), b"beta 99\n")
        .unwrap();
    let world = World::default();
    let ports = SchedulerPorts {
        files: &fs,
        clock: &clock,
        spawner: &spawner,
        random: &SimRandom::new(1),
    };
    let error = scheduler(ports, (&world, &states), false)
        .run(&Signals::default(), &mut Printed::default())
        .unwrap_err();
    assert_eq!(error.code(), Some(SCHEDULER_RUNNING));
    assert!(
        matches!(&error, ScheduleError::Running { host, pid, .. } if host.as_deref() == Some("beta") && pid.as_deref() == Some("99"))
    );
    drop(held);
    // Its lock taken, it writes its host and process id there.
    let signals = Signals::default();
    signals.interrupt.cancel();
    let code = scheduler(ports, (&world, &states), false)
        .run(&signals, &mut Printed::default())
        .unwrap();
    assert_eq!(code, 0);
    assert_eq!(
        fs.read(&files(&states).scheduler_lock()).unwrap(),
        b"alpha 4242\n"
    );
}

#[test]
fn mg_req_0748_signals_stop_the_scheduler() {
    for (again, terminate) in [(true, false), (false, true)] {
        let (fs, states) = (SimFileSystem::new(), States::default());
        let clock = clock();
        let spawner = Rc::new(SimSpawner::default());
        spawner.push(SimChildScript {
            stdout: STARTED.to_owned(),
            code: Some(0),
            hold: true,
            interrupted_code: Some(7),
        });
        let signals = Signals::default();
        let sent = signals.clone();
        let world = World {
            triggers: vec![cron("every_minute", "* * * * *")],
            on_tick: Some(Box::new(move |tick| {
                if tick == 2 {
                    if again {
                        sent.interrupt.cancel();
                        sent.interrupt_again.cancel();
                    }
                    if terminate {
                        sent.terminate.cancel();
                    }
                }
            })),
            ..World::default()
        };
        let ports = SchedulerPorts {
            files: &fs,
            clock: &clock,
            spawner: &*spawner,
            random: &SimRandom::new(1),
        };
        let code = scheduler(ports, (&world, &states), false)
            .run(&signals, &mut Printed::default())
            .unwrap();
        assert_eq!(code, 7);
        // The child was interrupted once, never killed, and its end recorded; a cancelled
        // run is not a failed one (MG-REQ-0737.1).
        assert_eq!(spawner.signals(0), (1, false));
        let state = files(&states).read().unwrap();
        assert_eq!(state.run_in_progress, None);
        assert_eq!(state.failed_runs, 0);
    }
}

/// A table with `fresh`, not due, whose oldest input was checked an hour ago.
#[cfg(test)]
pub fn judged(model: &str, breach: bool) -> (FreshTable, Judged) {
    let hour = Duration::from_secs(3600);
    (
        FreshTable {
            model: model.to_owned(),
            table: format!("gold.sales.{model}"),
            fresh_text: "1h".to_owned(),
            fresh: hour,
            raw: Arc::default(),
            readers: Arc::default(),
            owner: None,
        },
        Judged {
            checked_at: Some(Timestamp::from_unix_nanos(T)),
            age: Some(hour),
            due_at: None,
            due: false,
            breach,
        },
    )
}

#[test]
fn mg_req_0732_1_a_tick_records_the_tables_in_breach_and_those_out_of_it() {
    let (fs, clock, states) = (SimFileSystem::new(), clock(), States::default());
    let signals = Signals::default();
    let stop = signals.interrupt.clone();
    let world = World {
        fresh: vec![judged("late", true), judged("early", false)],
        on_tick: Some(Box::new(move |_| stop.cancel())),
        ..World::default()
    };
    let ports = SchedulerPorts {
        files: &fs,
        clock: &clock,
        spawner: &SimSpawner::default(),
        random: &SimRandom::new(1),
    };
    let mut printed = Printed::default();
    scheduler(ports, (&world, &states), false)
        .run(&signals, &mut printed)
        .unwrap();
    let tables = |model: &str| vec![format!("gold.sales.{model}")];
    assert_eq!(
        *world.breaches.borrow(),
        [(tables("late"), tables("early"))]
    );
}
