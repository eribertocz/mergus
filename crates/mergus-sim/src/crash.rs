//! Process crashes at a chosen step: every port call wrapped by a [`SimCrash`] is one step,
//! so a crash can fall between any two writes. A crash can also be planned at a crash point,
//! a port call that writes, which a scenario chooses from the list of its points
//! (MG-REQ-0119).

mod database;
mod file_system;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use mergus_ports::{Message, ObjectStore, PortError};

use crate::fault::CrashPoint;
use crate::rng::{SimRng, lock};

pub use database::CrashingDatabase;
pub use file_system::CrashingFileSystem;

/// When a crash planned at a crash point happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashTiming {
    /// The process dies just before the call, which does nothing.
    Before,
    /// The process dies just after the call, which takes effect, but whose caller sees a
    /// failure.
    After,
}

/// Where a [`SimCrash`] happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    Never,
    /// At this step, counted over every wrapped call.
    Step(u64),
    /// At this occurrence, from 0, of the calls of this point.
    Point {
        point: CrashPoint,
        occurrence: u64,
        timing: CrashTiming,
    },
}

#[derive(Debug)]
struct State {
    taken: u64,
    crashed: bool,
    /// How many calls of each point were made.
    calls: BTreeMap<CrashPoint, u64>,
    /// The point of the call the process died at, if it was a write.
    reached: Option<CrashPoint>,
}

/// Where the process dies. Each call of a port it wraps takes one step, counted from 0
/// across every wrapped port. The call of the crash step fails before it does anything, as
/// if the process died just before it, and so does every later call: the process is gone.
/// What the calls before it wrote stays in the wrapped ports; a [`crate::SimFileSystem`]
/// drops what was not on the disk when the scenario calls [`crate::SimFileSystem::crash`].
#[derive(Debug)]
pub struct SimCrash {
    plan: Plan,
    state: Mutex<State>,
}

impl SimCrash {
    /// Returns a crash at step `step`.
    #[must_use]
    pub const fn at(step: u64) -> Self {
        Self::new(Plan::Step(step))
    }

    /// Returns a crash that never happens.
    #[must_use]
    pub const fn never() -> Self {
        Self::new(Plan::Never)
    }

    /// Returns a crash at a step below `steps` drawn from `seed`, or one that never happens
    /// when `steps` is 0.
    #[must_use]
    pub fn drawn(seed: u64, steps: u64) -> Self {
        let step = SimRng::new(seed).below(steps);
        Self::new(if steps > 0 {
            Plan::Step(step)
        } else {
            Plan::Never
        })
    }

    /// Returns a crash at the call `occurrence`, from 0, of `point`, with `timing`.
    #[must_use]
    pub const fn at_point(point: CrashPoint, occurrence: u64, timing: CrashTiming) -> Self {
        Self::new(Plan::Point {
            point,
            occurrence,
            timing,
        })
    }

    /// Returns a crash at a point of `points`, at its first or second call, before or after
    /// it, all drawn from `seed`; one that never happens when `points` is empty.
    #[must_use]
    pub fn drawn_point(seed: u64, points: &[CrashPoint]) -> Self {
        let mut rng = SimRng::new(seed);
        let count = u64::try_from(points.len()).unwrap_or(u64::MAX);
        let index = usize::try_from(rng.below(count)).unwrap_or(0);
        let occurrence = rng.below(2);
        let timing = if rng.below(2) == 0 {
            CrashTiming::Before
        } else {
            CrashTiming::After
        };
        points.get(index).map_or_else(Self::never, |&point| {
            Self::at_point(point, occurrence, timing)
        })
    }

    const fn new(plan: Plan) -> Self {
        Self {
            plan,
            state: Mutex::new(State {
                taken: 0,
                crashed: false,
                calls: BTreeMap::new(),
                reached: None,
            }),
        }
    }

    /// Returns the step the process dies at, if it dies at a step.
    #[must_use]
    pub const fn step(&self) -> Option<u64> {
        match self.plan {
            Plan::Step(step) => Some(step),
            Plan::Never | Plan::Point { .. } => None,
        }
    }

    /// Returns the point the process is planned to die at, if it is.
    #[must_use]
    pub const fn point(&self) -> Option<CrashPoint> {
        match self.plan {
            Plan::Point { point, .. } => Some(point),
            Plan::Never | Plan::Step(_) => None,
        }
    }

    /// Returns whether the process has died.
    #[must_use]
    pub fn crashed(&self) -> bool {
        lock(&self.state).crashed
    }

    /// Returns the crash point of the call the process died at, when it died at a write.
    #[must_use]
    pub fn reached(&self) -> Option<CrashPoint> {
        lock(&self.state).reached
    }

    /// Takes one step for a call of `what` that writes nothing.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] at the crash step and after it.
    pub fn enter(&self, what: &str) -> Result<(), PortError> {
        let mut state = lock(&self.state);
        let step = state.taken;
        state.taken = state.taken.saturating_add(1);
        state.crashed |= self.plan == Plan::Step(step);
        if state.crashed {
            return Err(dead(what));
        }
        Ok(())
    }

    /// Takes one step for `call`, a call of `what` at `point`, and runs it unless the process
    /// dies before it.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the process dies before or just after the call,
    /// or is already dead; otherwise with the error of `call`.
    pub fn write<T>(
        &self,
        point: CrashPoint,
        what: &str,
        call: impl FnOnce() -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        let timing = {
            let mut state = lock(&self.state);
            let step = state.taken;
            state.taken = state.taken.saturating_add(1);
            if state.crashed {
                return Err(dead(what));
            }
            let calls = state.calls.entry(point).or_insert(0);
            let occurrence = *calls;
            *calls = calls.saturating_add(1);
            let timing = match self.plan {
                Plan::Step(at) if at == step => Some(CrashTiming::Before),
                Plan::Point {
                    point: planned,
                    occurrence: at,
                    timing,
                } if planned == point && at == occurrence => Some(timing),
                Plan::Never | Plan::Step(_) | Plan::Point { .. } => None,
            };
            if timing == Some(CrashTiming::Before) {
                state.crashed = true;
                state.reached = Some(point);
                return Err(dead(what));
            }
            timing
        };
        let result = call();
        if timing == Some(CrashTiming::After) {
            let mut state = lock(&self.state);
            state.crashed = true;
            state.reached = Some(point);
            return Err(PortError::Failed(Message::said(format!(
                "simulated crash: the process died just after {what}"
            ))));
        }
        result
    }
}

/// The failure of a call the dead process makes.
fn dead(what: &str) -> PortError {
    PortError::Failed(Message::said(format!(
        "simulated crash: the process is dead; refused {what}"
    )))
}

/// An object store whose calls take the steps of a [`SimCrash`]; `put`, `put_if` and
/// `delete` are its crash points.
pub struct CrashingObjectStore {
    inner: Arc<dyn ObjectStore>,
    crash: Arc<SimCrash>,
}

impl CrashingObjectStore {
    /// Returns `inner`, whose calls take the steps of `crash`.
    #[must_use]
    pub fn new(inner: Arc<dyn ObjectStore>, crash: Arc<SimCrash>) -> Self {
        Self { inner, crash }
    }
}

impl ObjectStore for CrashingObjectStore {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        self.crash.enter(&format!("get `{key}`"))?;
        self.inner.get(key)
    }

    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError> {
        self.crash
            .write(CrashPoint::ObjectPut, &format!("put `{key}`"), || {
                self.inner.put(key, bytes)
            })
    }

    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        self.crash
            .write(CrashPoint::ObjectPutIf, &format!("put `{key}`"), || {
                self.inner.put_if(key, bytes, expected)
            })
    }

    fn delete(&self, key: &str) -> Result<(), PortError> {
        self.crash
            .write(CrashPoint::ObjectDelete, &format!("remove `{key}`"), || {
                self.inner.delete(key)
            })
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError> {
        self.crash.enter(&format!("list `{prefix}`"))?;
        self.inner.list(prefix)
    }
}
