//! The campaign of the simulation scenarios: what each scenario lists and what its runs
//! reached, reported in the lines `cargo xtask simulation` reads (MG-REQ-0119, MG-REQ-0127,
//! MG-REQ-0129.3, MG-REQ-0135).
//!
//! Each scenario prints, on standard output:
//!
//! - `simulation-reached <scenario> <crash point> <fault class>` once per distinct triple a
//!   run reached, the crash point being `none` when the run did not crash at a write;
//! - `simulation-points <scenario> <listed> <reached>`: how many crash points it lists, and
//!   how many of them a run crashed at;
//! - `simulation-invariant <scenario> <invariant id>` once per invariant it checks;
//! - `simulation-time <scenario> <milliseconds>`: the simulated time its runs spent, which
//!   the release campaign counts (MG-REQ-0129.2).

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use crate::fault::{CrashPoint, FaultClass};

/// What one run of a scenario reached: the distinct pairs of crash point and fault class
/// its steps met, and the simulated time it spent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reached {
    /// The pairs of crash point, `None` when the step did not crash at a write, and fault
    /// class met.
    pub pairs: BTreeSet<(Option<CrashPoint>, FaultClass)>,
    /// The time the simulated clocks of the run advanced.
    pub simulated: Duration,
}

impl Reached {
    /// Records one step that crashed at `crash`, if it did, and met `faults`. A crash at a
    /// point is the fault class [`FaultClass::Crash`].
    pub fn step(
        &mut self,
        crash: Option<CrashPoint>,
        faults: impl IntoIterator<Item = FaultClass>,
    ) {
        if crash.is_some() {
            self.pairs.insert((crash, FaultClass::Crash));
        }
        for fault in faults {
            self.pairs.insert((crash, fault));
        }
    }
}

/// The coverage of one scenario over its seeds.
#[derive(Clone, Debug)]
pub struct Coverage {
    scenario: String,
    listed: BTreeSet<CrashPoint>,
    invariants: Vec<String>,
    points: BTreeSet<CrashPoint>,
    triples: BTreeSet<(Option<CrashPoint>, FaultClass)>,
    simulated: Duration,
}

impl Coverage {
    /// The coverage of `scenario`, whose crash points are `listed` and which checks
    /// `invariants`, before any run.
    #[must_use]
    pub fn new(scenario: &str, listed: &[CrashPoint], invariants: &[&str]) -> Self {
        Self {
            scenario: scenario.to_owned(),
            listed: listed.iter().copied().collect(),
            invariants: invariants.iter().map(|id| (*id).to_owned()).collect(),
            points: BTreeSet::new(),
            triples: BTreeSet::new(),
            simulated: Duration::ZERO,
        }
    }

    /// Adds what one run reached.
    pub fn record(&mut self, reached: &Reached) {
        for &(point, fault) in &reached.pairs {
            if let Some(point) = point.filter(|point| self.listed.contains(point)) {
                self.points.insert(point);
            }
            self.triples.insert((point, fault));
        }
        self.simulated = self.simulated.saturating_add(reached.simulated);
    }

    /// The listed crash points no run crashed at.
    #[must_use]
    pub fn missed(&self) -> Vec<CrashPoint> {
        self.listed.difference(&self.points).copied().collect()
    }

    /// The fault classes the runs injected.
    #[must_use]
    pub fn faults(&self) -> BTreeSet<FaultClass> {
        self.triples.iter().map(|(_, fault)| *fault).collect()
    }

    /// The report lines of the scenario.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let scenario = &self.scenario;
        let mut lines: Vec<String> = self
            .triples
            .iter()
            .map(|(point, fault)| {
                let point = point.map_or("none", CrashPoint::name);
                format!("simulation-reached {scenario} {point} {fault}")
            })
            .collect();
        lines.push(format!(
            "simulation-points {scenario} {} {}",
            self.listed.len(),
            self.points.len()
        ));
        lines.extend(
            self.invariants
                .iter()
                .map(|id| format!("simulation-invariant {scenario} {id}")),
        );
        lines.push(format!(
            "simulation-time {scenario} {}",
            self.simulated.as_millis()
        ));
        lines
    }
}

/// A seed that broke an invariant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedFailure {
    /// The seed.
    pub seed: u64,
    /// The step that broke it, its violation and the minimal case that still fails.
    pub message: String,
}

/// Runs `count` seeds of `simulator` from `first`, recording what each reached in
/// `coverage`. The seeds run on as many threads as the machine has, each seed on one thread
/// from its start to its end, so each stays replayable alone; the coverage does not depend on
/// the threads. When seeds break an invariant, the failure is the lowest of them.
///
/// # Errors
///
/// Fails with the lowest seed that breaks an invariant: its step, its violation and the
/// minimal case that still fails. Seeds past the largest number are not run.
pub fn run_seeds<S>(
    simulator: &crate::Simulator<S>,
    coverage: &mut Coverage,
    first: u64,
    count: u64,
) -> Result<(), SeedFailure>
where
    S: crate::Scenario + Sync,
    S::Step: Send,
{
    let last = first.saturating_add(count);
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let threads = u64::try_from(threads).unwrap_or(1).clamp(1, count.max(1));
    let step = usize::try_from(threads).unwrap_or(1);
    let results: Vec<Worked<S::Step>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|thread| {
                let seeds = (first..last).skip(usize::try_from(thread).unwrap_or(0));
                scope.spawn(move || work(simulator, seeds.step_by(step)))
            })
            .collect();
        workers
            .into_iter()
            .zip(first..)
            .map(|(worker, seed)| worker.join().unwrap_or((Vec::new(), Some(Err(seed)))))
            .collect()
    });
    let mut lowest: Option<SeedFailure> = None;
    for (reached, failed) in results {
        for met in &reached {
            coverage.record(met);
        }
        let failed = failed.map(|failed| match failed {
            Ok((seed, failure)) => describe(simulator, &coverage.scenario, seed, &failure),
            Err(seed) => panicked(&coverage.scenario, seed),
        });
        if let Some(failed) = failed
            && lowest
                .as_ref()
                .is_none_or(|lowest| failed.seed < lowest.seed)
        {
            lowest = Some(failed);
        }
    }
    lowest.map_or(Ok(()), Err)
}

/// What one thread of [`run_seeds`] did: what each seed reached, and the first seed that
/// broke an invariant, with its failure, or panicked.
type Worked<Step> = (
    Vec<Reached>,
    Option<Result<(u64, crate::Failure<Step>), u64>>,
);

/// Runs `seeds` one after the other, until one fails.
fn work<S: crate::Scenario>(
    simulator: &crate::Simulator<S>,
    seeds: impl Iterator<Item = u64>,
) -> Worked<S::Step> {
    let mut reached = Vec::new();
    for seed in seeds {
        let run = catch_unwind(AssertUnwindSafe(|| simulator.run_reached(seed)));
        let Ok((outcome, met)) = run else {
            return (reached, Some(Err(seed)));
        };
        reached.push(met);
        if let crate::Outcome::Failed(failure) = outcome {
            return (reached, Some(Ok((seed, failure))));
        }
    }
    (reached, None)
}

/// The failure of `seed`, whose run panicked.
fn panicked(scenario: &str, seed: u64) -> SeedFailure {
    SeedFailure {
        seed,
        message: format!("seed {seed} of {scenario} panicked: its replay shows where"),
    }
}

/// The failure of `seed`, with the minimal case that still fails.
fn describe<S: crate::Scenario>(
    simulator: &crate::Simulator<S>,
    scenario: &str,
    seed: u64,
    failure: &crate::Failure<S::Step>,
) -> SeedFailure {
    let minimal = simulator.shrink(failure);
    SeedFailure {
        seed,
        message: format!(
            "seed {seed} breaks {scenario} at step {}: {}\nminimal case: {:?}",
            failure.steps.len().saturating_sub(1),
            failure.violation,
            minimal.steps
        ),
    }
}
