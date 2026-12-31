//! The two halves of a schedule: a trigger that only loads (MG-REQ-0733.8), and loads that go on
//! while the models are paused (MG-REQ-0737.4, MG-REQ-0756.4).

use std::collections::BTreeSet;

use mergus_load::SourceCheck;
use mergus_ports::Timestamp;
use mergus_project::{Schedule, Trigger, TriggerLoad};
use mergus_schedule::{ScheduleState, StateStore as _, StatusFacts, schedule_status};
use mergus_sim::SimChildScript;
use serde_json::json;

use super::driver::{States, files, judged};
use super::safety::{ends, schedule, started};
use super::world::{World, cron, source};

/// `trigger`, which loads `names`, or every table, and runs no model.
#[cfg(test)]
fn loading(mut trigger: Trigger, names: Option<&[&str]>) -> Trigger {
    trigger.load = Some(names.map_or(TriggerLoad::All, |names| {
        TriggerLoad::Named(names.iter().map(|name| (*name).to_owned()).collect())
    }));
    trigger
}

/// A child whose loads fail, and which ends with `code`.
#[cfg(test)]
fn loads_failed(run_id: &str, code: i32) -> SimChildScript {
    let finished = "{\"type\":\"run_finished\",\"failed_part\":\"loads\"}\n";
    SimChildScript {
        stdout: format!("{}{finished}", started(run_id)),
        ..ends(run_id, code)
    }
}

/// The command of each child, with the names it is given.
#[cfg(test)]
fn commands(spawned: &[Vec<String>]) -> Vec<Vec<&str>> {
    let named = spawned.iter().map(|args| {
        let words = args.iter().map(String::as_str);
        let mut words = words.filter(|word| !["--env", "prod", "--json"].contains(word));
        let mut named = vec![words.next().unwrap()];
        named.extend(
            words.skip_while(|word| *word == "--retries-left" || word.parse::<u32>().is_ok()),
        );
        named
    });
    named.collect()
}

#[test]
fn mg_req_0733_8_a_trigger_that_loads_runs_no_model() {
    let states = States::default();
    let world = World {
        triggers: vec![
            loading(cron("stock", "1 8 * * *"), Some(&["till", "raw.stock"])),
            loading(cron("rates", "1 8 * * *"), Some(&["bank"])),
            cron("morning", "1 8 * * *"),
            loading(cron("later", "4 8 * * *"), None),
        ],
        ..World::default()
    };
    let children = vec![ends("r1", 0), ends("l1", 1), ends("l2", 1)];
    let (_, printed, spawned) = schedule(&states, world, children, 6);
    // The models run, then the loads that waited for them, together; no error of theirs counts,
    // and none is started again.
    assert_eq!(
        commands(&spawned),
        [
            vec!["run"],
            vec!["load", "bank", "raw.stock", "till"],
            vec!["load"]
        ],
        "{:?}",
        printed.decisions
    );
    let state = files(&states).read().unwrap();
    assert_eq!((state.failed_runs, state.retry), (0, None));
    assert_eq!(state.pending_loads, None);
}

/// A run whose loads failed says nothing of its models: it tried them again itself.
#[test]
fn mg_req_0737_4_failed_loads_do_not_count() {
    let states = States::default();
    let world = World {
        triggers: vec![cron("every_minute", "* * * * *")],
        pause_after: Some(2),
        ..World::default()
    };
    let children = vec![
        ends("m1", 1),
        loads_failed("l1", 3),
        loads_failed("l2", 1),
        loads_failed("l3", 1),
    ];
    let (world, _, spawned) = schedule(&states, world, children, 4);
    assert_eq!(commands(&spawned), [["run"]; 4]);
    let state = files(&states).read().unwrap();
    assert_eq!((state.failed_runs, state.retry), (1, None));
    assert!(!state.paused);
    assert!(world.brakes.borrow().is_empty());
}

/// While the models are paused a trigger on a source loads that source alone.
#[test]
fn mg_req_0756_4_a_source_with_news_loads_while_models_are_paused() {
    let states = States::default();
    files(&states).update(|state| state.paused = true).unwrap();
    let world = World {
        triggers: vec![source("new_orders", "orders", 5)],
        sources: vec![SourceCheck::Fired(Vec::new())].into(),
        ..World::default()
    };
    let (_, _, spawned) = schedule(&states, world, vec![ends("l1", 0)], 3);
    assert_eq!(commands(&spawned), [["load", "orders"]]);
    let state = files(&states).read().unwrap();
    // The models that read it wait.
    let waiting = state.pending.unwrap().selections;
    assert_eq!(waiting, Some(BTreeSet::from(["source:orders+".to_owned()])));
}

/// What the schedule loads is told by its names, or as `all`.
#[test]
fn mg_req_0750_1_the_status_tells_the_loads() {
    let schedule = Schedule {
        time_zone: jiff::tz::TimeZone::UTC,
        time_zone_name: "UTC".to_owned(),
        pause_after: 3,
        triggers: vec![
            loading(cron("some", "1 8 * * *"), Some(&["till", "raw.stock"])),
            loading(cron("every", "1 8 * * *"), None),
            cron("models", "1 8 * * *"),
        ],
    };
    let now = Timestamp::from_unix_nanos(0);
    let mut state = ScheduleState::default();
    let fresh = [judged("revenue", false), judged("orders", true)];
    let told = |state: &ScheduleState| {
        let facts = StatusFacts {
            environment: "prod",
            scheduler_running: false,
            state,
            lease: None,
            schedule: &schedule,
            fresh: &fresh,
            now,
        };
        schedule_status(&facts).unwrap().value().clone()
    };
    let before = told(&state);
    let loads = |index: usize| before["triggers"][index].get("load").cloned();
    assert_eq!(before["triggers"][0]["name"], "every");
    assert_eq!(loads(0), Some(json!(["all"])));
    assert_eq!(loads(1), None);
    assert_eq!(loads(2), Some(json!(["till", "raw.stock"])));
    assert_eq!(before.get("pending_loads"), None);
    let hour = |model: &str| json!({"model": model, "fresh": "1h", "age_seconds": 3600});
    assert_eq!(before["tables"], json!([hour("orders"), hour("revenue")]));

    state.add_loads(now, "some", Some(&["till".to_owned()]));
    assert_eq!(told(&state)["pending_loads"], json!(["till"]));
    state.add_loads(now, "every", None);
    assert_eq!(told(&state)["pending_loads"], json!(["all"]));
}

/// Each half is kept across a restart; a state of before had one pause, of both.
#[test]
fn mg_req_0749_the_state_of_each_half_is_kept() {
    let mut state = ScheduleState {
        paused: true,
        loads_paused: false,
        ..ScheduleState::default()
    };
    let now = Timestamp::from_unix_nanos(2_000_000);
    state.add_loads(now, "first", Some(&["till".to_owned()]));
    state.add_loads(now, "second", Some(&["bank".to_owned()]));
    let states = States::default();
    files(&states)
        .update(|stored| *stored = state.clone())
        .unwrap();
    assert_eq!(files(&states).read().unwrap(), state);
    let waiting = state.pending_loads.clone().unwrap();
    assert_eq!(waiting.reasons, ["first", "second"]);
    let both = BTreeSet::from(["bank", "till"].map(str::to_owned));
    assert_eq!(waiting.selections, Some(both));
    // Every table, once one trigger asks for all of them.
    state.add_loads(now, "third", None);
    state.add_loads(now, "fourth", Some(&["till".to_owned()]));
    assert_eq!(state.pending_loads.unwrap().selections, None);

    for paused in [true, false] {
        files(&states)
            .update(|stored| (stored.paused, stored.loads_paused) = (paused, false))
            .unwrap();
        let kept = states.read("prod").unwrap().unwrap();
        let before = kept.replace("\"loads_paused\":false,", "");
        assert_ne!(before, kept);
        states.put("prod", &before);
        let read = files(&states).read().unwrap();
        assert_eq!((read.paused, read.loads_paused), (paused, paused));
    }
}
