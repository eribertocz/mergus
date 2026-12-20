//! The invariants of publication under `mergus-sim` (MG-REQ-0198): INV-01 (MG-REQ-0140), the
//! failure semantics of every stage (MG-REQ-0706), INV-08 (MG-REQ-0147), INV-05
//! (MG-REQ-0144), no mixed versions at any level (MG-REQ-0525) and INV-03 (MG-REQ-0142);
//! and INV-10 (MG-REQ-0149), the outputs of a fixed project compared with those of Linux
//! x86_64; and MG-REQ-0102, a reader polling the pointer during a publication that fails at
//! each step of stage 6.
//!
//! Each is a seeded scenario: the seed draws its runs and the faults of MG-REQ-0161 they meet
//! (a crash between any two writes, a DuckLake catalog error, a failed step, concurrent
//! writers and readers interleaved call by call). Gold is a simulated lake ([`lake`]).
//!
//! `cargo xtask simulation` chooses the seeds through the environment:
//! `MERGUS_SIMULATION_FIRST_SEED` and `MERGUS_SIMULATION_SEEDS` (by default 16 seeds from 0),
//! and `MERGUS_SIMULATION_COMMIT`, the commit named in the replay command of a failure.

#[cfg(test)]
mod chains;
#[cfg(test)]
mod determinism;
#[cfg(test)]
mod failures;
#[cfg(test)]
mod files;
#[cfg(test)]
mod lake;
#[cfg(test)]
mod pointer;
#[cfg(test)]
mod readers;
#[cfg(test)]
mod stages;
#[cfg(test)]
mod tokens;
#[cfg(test)]
mod turns;
#[cfg(test)]
mod visibility;
#[cfg(test)]
mod world;
#[cfg(test)]
mod writers;

use std::panic::{AssertUnwindSafe, catch_unwind};

use mergus_sim::{Outcome, Scenario, Simulator, Violation};

/// The seeds of a plain `cargo test`.
const DEFAULT_SEEDS: u64 = 16;

/// Runs the seeds `cargo xtask simulation` chooses of `scenario`, which checks `invariant`,
/// and fails on the first seed that breaks it, with its minimal case and its replay command.
///
/// # Panics
///
/// Panics on the first seed that breaks the invariant, or when the seeds overflow.
#[cfg(test)]
pub fn simulate<S: Scenario>(invariant: &str, scenario: S) {
    let first = number("MERGUS_SIMULATION_FIRST_SEED", 0);
    let seeds = number("MERGUS_SIMULATION_SEEDS", DEFAULT_SEEDS);
    let simulator = Simulator::new(scenario);
    if seeds == 1 {
        // A replay shows every step and its result.
        for record in simulator.replay(first, simulator.steps(first)) {
            println!(
                "step {}: {:?} -> {:?}",
                record.index, record.step, record.result
            );
        }
    }
    for seed in first..first.checked_add(seeds).unwrap() {
        if let Outcome::Failed(failure) = simulator.run(seed) {
            let minimal = simulator.shrink(&failure);
            panic!(
                "seed {seed} breaks {invariant} at step {}: {}\nminimal case: {:?}\nreplay: {}",
                failure.steps.len() - 1,
                failure.violation,
                minimal.steps,
                replay_command(seed)
            );
        }
    }
    println!(
        "simulation: {invariant}: seeds {first}..{} passed",
        first + seeds
    );
}

/// Runs `run`, a panic becoming a violation.
///
/// # Errors
///
/// Fails with the violation of `run`, or the message of its panic.
#[cfg(test)]
pub fn guarded<T>(run: impl FnOnce() -> Result<T, Violation>) -> Result<T, Violation> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
            .unwrap_or_default();
        Err(Violation::new(format!("panicked: {message}")))
    })
}

/// Fails with `message` unless `holds`.
///
/// # Errors
///
/// Fails with a violation of `message` when `holds` is false.
#[cfg(test)]
pub fn ensure(holds: bool, message: impl FnOnce() -> String) -> Result<(), Violation> {
    if holds {
        Ok(())
    } else {
        Err(Violation::new(message()))
    }
}

/// Reads the environment variable `name` as a number, or `default` when it is not set.
#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "MG-REQ-0198: `cargo xtask simulation` chooses the seeds of the test through the \
              environment, the only input a test binary takes besides its filters"
)]
fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |value| {
        value
            .parse()
            .unwrap_or_else(|_| panic!("{name} is not a number: {value}"))
    })
}

/// The command that replays `seed` (MG-REQ-0162).
#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "MG-REQ-0198: `cargo xtask simulation` names the commit under test through the \
              environment"
)]
fn replay_command(seed: u64) -> String {
    let commit = std::env::var("MERGUS_SIMULATION_COMMIT")
        .map_or_else(|_| String::new(), |sha| format!(" --commit {sha}"));
    format!("cargo xtask simulation --seed {seed}{commit}")
}
