//! A simulated object store: errors, latency, partial responses and lost writes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mergus_ports::{Clock, ObjectStore, Operation, Place, PortError, PortName};

use crate::SimClock;
use crate::fault::FaultClass;
use crate::rng::{Rate, SimRng, lock};

/// The object-store faults to inject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectStoreFaults {
    /// How often a call fails.
    pub error: Rate,
    /// How often a call first waits `latency_duration` on the simulated clock.
    pub latency: Rate,
    /// How long a slow call waits.
    pub latency_duration: Duration,
    /// How often `get` returns only a prefix of the object.
    pub partial: Rate,
    /// How often `put` reports success but stores nothing.
    pub lost_write: Rate,
}

#[derive(Debug)]
struct State {
    rng: SimRng,
    faults: ObjectStoreFaults,
    objects: BTreeMap<String, Vec<u8>>,
    /// The fault classes injected so far.
    injected: BTreeSet<FaultClass>,
}

/// Objects in memory, with injected faults. Latency advances the shared [`SimClock`].
///
/// A completed `put`, `put_if` or `delete` is durable, as an object store's is
/// (MG-REQ-0118.1): a crash, which ends the calls of a process, keeps every object it
/// completed, and nothing of a call it did not reach.
#[derive(Debug)]
pub struct SimObjectStore {
    clock: Arc<SimClock>,
    state: Mutex<State>,
}

impl SimObjectStore {
    /// Returns an empty store with the given seed, faults and clock.
    #[must_use]
    pub const fn new(seed: u64, faults: ObjectStoreFaults, clock: Arc<SimClock>) -> Self {
        Self {
            clock,
            state: Mutex::new(State {
                rng: SimRng::new(seed),
                faults,
                objects: BTreeMap::new(),
                injected: BTreeSet::new(),
            }),
        }
    }

    /// Replaces the faults to inject from the next call on, as when a check reads the store
    /// without faults.
    pub fn set_faults(&self, faults: ObjectStoreFaults) {
        lock(&self.state).faults = faults;
    }

    /// Returns the fault classes injected so far.
    #[must_use]
    pub fn injected(&self) -> BTreeSet<FaultClass> {
        lock(&self.state).injected.clone()
    }

    /// Draws the latency and error faults of one call of `operation` on `key`.
    fn enter(&self, state: &mut State, operation: Operation, key: &str) -> Result<(), PortError> {
        let faults = state.faults;
        if state.rng.hits(faults.latency) {
            self.clock.sleep(faults.latency_duration);
            state.injected.insert(FaultClass::ObjectStoreLatency);
        }
        if state.rng.hits(faults.error) {
            state.injected.insert(FaultClass::ObjectStoreError);
            return Err(PortError::Unreachable(
                place(operation, key).because("simulated object-store error"),
            ));
        }
        Ok(())
    }
}

/// The place of `operation` on `key`.
fn place(operation: Operation, key: &str) -> Place {
    Place::new(PortName::ObjectStore, operation, key)
}

impl ObjectStore for SimObjectStore {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        let mut state = lock(&self.state);
        self.enter(&mut state, Operation::Get, key)?;
        let faults = state.faults;
        let partial = state.rng.hits(faults.partial);
        let mut bytes = state
            .objects
            .get(key)
            .cloned()
            .ok_or_else(|| PortError::NotFound(place(Operation::Get, key)))?;
        if partial && !bytes.is_empty() {
            state
                .injected
                .insert(FaultClass::ObjectStorePartialResponse);
            let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            let kept = usize::try_from(state.rng.below(length)).unwrap_or(0);
            bytes.truncate(kept);
        }
        Ok(bytes)
    }

    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        self.enter(&mut state, Operation::Put, key)?;
        let faults = state.faults;
        if state.rng.hits(faults.lost_write) {
            state.injected.insert(FaultClass::ObjectStoreLostWrite);
        } else {
            state.objects.insert(key.to_owned(), bytes.to_vec());
        }
        Ok(())
    }

    /// Decides and writes under one lock. Latency and errors are injected as for `put`; a
    /// conditional write is never lost.
    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        self.enter(&mut state, Operation::Put, key)?;
        if state.objects.get(key).map(Vec::as_slice) != expected {
            return Err(PortError::Conflict(key.to_owned()));
        }
        state.objects.insert(key.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        self.enter(&mut state, Operation::Delete, key)?;
        state
            .objects
            .remove(key)
            .map(|_| ())
            .ok_or_else(|| PortError::NotFound(place(Operation::Delete, key)))
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        let mut state = lock(&self.state);
        self.enter(&mut state, Operation::List, prefix)?;
        Ok(state
            .objects
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect())
    }
}
