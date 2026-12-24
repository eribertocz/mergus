//! MG-REQ-0735 under `mergus-sim` (MG-REQ-0127): `cron` triggers due at the same instant fire
//! together, in an order the seed draws ([`SimTriggers`]), at ticks the scheduler runs busy or
//! free as the seed draws. Whatever their order, the ticks decide the same runs as with the
//! triggers in the order of the file: each free tick starts at most one run, with the reasons
//! of every trigger that fired since the last run started, none lost and none twice.

#![cfg(test)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use mergus_ports::{Clock, Random, Timestamp};
use mergus_project::{Schedule, Trigger};
use mergus_schedule::{ScheduleState, Tick, tick};
use mergus_sim::{ClockFaults, FaultClass, Reached, Scenario, SimClock, SimTriggers, Violation};

use super::simulation::{Campaign, simulate};
use super::world::cron;

/// The scenario of simultaneous triggers.
const CAMPAIGN: Campaign = Campaign {
    name: "triggers",
    points: &[],
    invariants: &[],
};

/// The triggers of the schedule, in the order of the file: two hourly ones due together,
/// one every half hour, due with them on the hour, and a daily one.
const TRIGGERS: [(&str, &str, u64); 4] = [
    ("hourly", "0 * * * *", 3_600),
    ("upstream", "0 * * * *", 3_600),
    ("half_hour", "*/30 * * * *", 1_800),
    ("daily", "0 0 * * *", 86_400),
];

/// 2027-01-15T00:00:00Z, a Friday.
const START: i128 = 1_799_971_200_000_000_000;

/// One instant at which triggers are due: whether the tick finds a run in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instant {
    busy: bool,
}

/// The ticks of a day of triggers.
pub struct Simultaneous;

/// The state of the schedule ticked with the triggers in the order drawn, and the same ticked
/// with them in the order of the file.
pub struct Ticked {
    clock: Arc<SimClock>,
    triggers: SimTriggers,
    drawn: ScheduleState,
    filed: ScheduleState,
    /// The reasons fired since the last run started, by the drawn order.
    fired: BTreeSet<String>,
    reached: Reached,
}

impl Scenario for Simultaneous {
    type Step = Instant;
    type State = Ticked;

    fn generate(&self, random: &dyn Random) -> Vec<Instant> {
        (0..8)
            .map(|_| Instant {
                busy: random.next_u64().is_multiple_of(3),
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Ticked {
        let start = Timestamp::from_unix_nanos(START);
        let clock = Arc::new(SimClock::new(seed, start, ClockFaults::default()));
        let triggers = SimTriggers::new(seed, Arc::clone(&clock));
        for (name, _, every) in TRIGGERS {
            for at in (every..=86_400).step_by(usize::try_from(every).unwrap()) {
                triggers.schedule(name, Duration::from_secs(at));
            }
        }
        let drawn = ScheduleState {
            last_tick: Some(start),
            ..ScheduleState::default()
        };
        let filed = drawn.clone();
        Ticked {
            clock,
            triggers,
            drawn,
            filed,
            fired: BTreeSet::new(),
            reached: Reached::default(),
        }
    }

    fn apply(&self, state: &mut Ticked, instant: &Instant) -> Result<(), Violation> {
        let names = state.triggers.fire_next();
        if names.len() > 1 {
            state.reached.step(None, [FaultClass::SimultaneousTriggers]);
        }
        let now = state.clock.now();
        let in_order = |order: &[String]| -> Schedule {
            let mut triggers: Vec<Trigger> = order
                .iter()
                .filter_map(|name| {
                    let (_, expression, _) = TRIGGERS.iter().find(|(known, ..)| known == name)?;
                    Some(cron(name, expression))
                })
                .collect();
            for (name, expression, _) in TRIGGERS {
                if !order.iter().any(|fired| fired == name) {
                    triggers.push(cron(name, expression));
                }
            }
            schedule(triggers)
        };
        let filed: Vec<String> = TRIGGERS
            .iter()
            .map(|(name, ..)| (*name).to_owned())
            .collect();
        let drawn = run(&mut state.drawn, &in_order(&names), now, instant.busy);
        let reference = run(&mut state.filed, &in_order(&filed), now, instant.busy);
        state.fired.extend(names.iter().map(|name| reason(name)));
        check(state, drawn, reference, instant.busy)
    }

    fn reached(&self, state: &Ticked) -> Reached {
        let mut reached = state.reached.clone();
        reached.simulated = state.clock.monotonic().elapsed();
        reached
    }
}

/// The reason a `cron` trigger gives when it fires.
fn reason(name: &str) -> String {
    format!("trigger `{name}` fired at its time")
}

fn schedule(triggers: Vec<Trigger>) -> Schedule {
    Schedule {
        time_zone: jiff::tz::TimeZone::UTC,
        time_zone_name: "UTC".to_owned(),
        pause_after: 3,
        triggers,
    }
}

/// One tick of `state` at `now`; the reasons of the run it starts, if any.
fn run(
    state: &mut ScheduleState,
    schedule: &Schedule,
    now: Timestamp,
    busy: bool,
) -> Option<BTreeSet<String>> {
    let at = Tick {
        now,
        schedule,
        fresh: &[],
        busy,
        leased: false,
        gold: &[],
    };
    let decision = tick(state, &at, &std::collections::BTreeMap::new());
    decision
        .start
        .map(|(reasons, _)| reasons.into_iter().collect())
}

/// Checks one tick: the drawn order decides what the order of the file decides, a busy tick
/// starts nothing, and a run starts with every reason fired since the last one.
fn check(
    state: &mut Ticked,
    drawn: Option<BTreeSet<String>>,
    reference: Option<BTreeSet<String>>,
    busy: bool,
) -> Result<(), Violation> {
    let pending = |state: &ScheduleState| {
        state
            .pending
            .as_ref()
            .map(|pending| pending.reasons.iter().cloned().collect::<BTreeSet<_>>())
    };
    if drawn != reference || pending(&state.drawn) != pending(&state.filed) {
        return Err(Violation::new(format!(
            "the order of simultaneous triggers changed the decision: {drawn:?} against \
             {reference:?}"
        )));
    }
    if busy && drawn.is_some() {
        return Err(Violation::new("a busy tick started a run"));
    }
    if let Some(reasons) = drawn {
        if reasons != state.fired {
            return Err(Violation::new(format!(
                "a run started with {reasons:?}, not the reasons fired {:?}",
                state.fired
            )));
        }
        state.fired.clear();
    }
    Ok(())
}

#[test]
fn mg_req_0735_simultaneous_triggers_fire_together() {
    simulate(&CAMPAIGN, Simultaneous, &[]);
}
