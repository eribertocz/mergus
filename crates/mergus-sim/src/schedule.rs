//! Concurrent writers and readers, and simultaneous triggers, ordered from a seed.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mergus_ports::Clock;

use crate::SimClock;
use crate::rng::{SimRng, lock};

/// One turn of an interleaving: the actor that moves, by its position, and its step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn<T> {
    /// The position of the actor among those interleaved, from 0.
    pub actor: usize,
    /// The step the actor takes.
    pub step: T,
}

/// Interleaves concurrent actors, such as writers and readers, in an order drawn from a seed.
#[derive(Debug)]
pub struct SimScheduler {
    rng: Mutex<SimRng>,
}

impl SimScheduler {
    /// Returns a scheduler that draws its orders from `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            rng: Mutex::new(SimRng::new(seed)),
        }
    }

    /// Returns every step of `actors` as one sequence of turns: each actor's steps keep
    /// their order, and the actor of each turn is drawn among those with steps left.
    #[must_use]
    pub fn interleave<T>(&self, actors: Vec<Vec<T>>) -> Vec<Turn<T>> {
        let mut rng = lock(&self.rng);
        let mut queues: Vec<_> = actors
            .into_iter()
            .map(|steps| steps.into_iter().peekable())
            .collect();
        let mut turns = Vec::new();
        loop {
            let ready: Vec<usize> = queues
                .iter_mut()
                .enumerate()
                .filter_map(|(actor, queue)| queue.peek().is_some().then_some(actor))
                .collect();
            let count = u64::try_from(ready.len()).unwrap_or(u64::MAX);
            let drawn = usize::try_from(rng.below(count)).unwrap_or(0);
            let Some(&actor) = ready.get(drawn) else {
                return turns;
            };
            if let Some(step) = queues.get_mut(actor).and_then(Iterator::next) {
                turns.push(Turn { actor, step });
            }
        }
    }
}

/// Triggers due at instants of a [`SimClock`]'s monotonic time. Several triggers can be due
/// at the same instant; they then fire together, in an order drawn from a seed.
#[derive(Debug)]
pub struct SimTriggers {
    clock: Arc<SimClock>,
    state: Mutex<TriggerState>,
}

#[derive(Debug)]
struct TriggerState {
    rng: SimRng,
    pending: BTreeMap<Duration, Vec<String>>,
}

impl SimTriggers {
    /// Returns no trigger, on `clock`, drawing orders from `seed`.
    #[must_use]
    pub const fn new(seed: u64, clock: Arc<SimClock>) -> Self {
        Self {
            clock,
            state: Mutex::new(TriggerState {
                rng: SimRng::new(seed),
                pending: BTreeMap::new(),
            }),
        }
    }

    /// Schedules the trigger `name` at `at` of the clock's monotonic time.
    pub fn schedule(&self, name: impl Into<String>, at: Duration) {
        lock(&self.state)
            .pending
            .entry(at)
            .or_default()
            .push(name.into());
    }

    /// Advances the clock, without waiting, to the earliest instant a trigger is due, if it
    /// is still ahead, and returns every trigger due at that instant, in an order drawn from
    /// the seed. Returns nothing when no trigger is pending.
    pub fn fire_next(&self) -> Vec<String> {
        let mut state = lock(&self.state);
        let Some((at, mut names)) = state.pending.pop_first() else {
            return Vec::new();
        };
        let now = self.clock.monotonic().elapsed();
        if at > now {
            self.clock.advance(at.saturating_sub(now));
        }
        state.rng.shuffle(&mut names);
        names
    }
}
