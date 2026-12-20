//! Concurrent runs interleaved call by call in an order drawn from a seed. Each run is a
//! thread; each call of its ports waits for the run's turn and passes it on when it returns,
//! so the same seed gives the same order of calls whatever the threads do.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use mergus_ports::Random;
use mergus_sim::SimRandom;

#[derive(Debug)]
struct State {
    current: Option<usize>,
    alive: Vec<bool>,
    random: SimRandom,
    log: Vec<(usize, String)>,
}

impl State {
    /// Gives the turn to a run drawn among those still running.
    fn draw(&mut self) {
        let alive: Vec<usize> = (0..self.alive.len()).filter(|at| self.alive[*at]).collect();
        let count = u64::try_from(alive.len()).unwrap();
        self.current = (count > 0).then(|| {
            let drawn = usize::try_from(self.random.next_u64() % count).unwrap();
            alive[drawn]
        });
    }
}

/// The order of the calls of `actors` runs.
#[derive(Debug)]
pub struct Turns {
    state: Mutex<State>,
    changed: Condvar,
}

impl Turns {
    pub fn new(seed: u64, actors: usize) -> Arc<Self> {
        let mut state = State {
            current: None,
            alive: vec![true; actors],
            random: SimRandom::new(seed),
            log: Vec::new(),
        };
        state.draw();
        Arc::new(Self {
            state: Mutex::new(state),
            changed: Condvar::new(),
        })
    }

    /// The seat of run `actor` and its presence, which ends the run when dropped.
    pub fn enter(self: &Arc<Self>, actor: usize) -> (Seat, Presence) {
        let seat = Seat {
            turns: Arc::clone(self),
            actor,
        };
        (seat.clone(), Presence(seat))
    }

    /// Every call taken, by its run, in order.
    pub fn log(&self) -> Vec<(usize, String)> {
        self.lock().log.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Where one run sits: its calls take turns.
#[derive(Clone, Debug)]
pub struct Seat {
    turns: Arc<Turns>,
    actor: usize,
}

impl Seat {
    /// Waits for the run's turn to make the call `what`; the turn passes when the returned
    /// guard is dropped.
    pub fn turn(&self, what: &str) -> Turn {
        let mut state = self.turns.lock();
        while state.current != Some(self.actor) {
            state = self
                .turns
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state.log.push((self.actor, what.to_owned()));
        Turn { seat: self.clone() }
    }
}

/// One call in progress.
pub struct Turn {
    seat: Seat,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.seat.turns.lock();
        state.draw();
        self.seat.turns.changed.notify_all();
    }
}

/// A run still running; dropped when its thread ends, even by a panic.
pub struct Presence(Seat);

impl Drop for Presence {
    fn drop(&mut self) {
        let turns = &self.0.turns;
        let mut state = turns.lock();
        state.alive[self.0.actor] = false;
        if state.current == Some(self.0.actor) || state.current.is_none() {
            state.draw();
        }
        turns.changed.notify_all();
    }
}
