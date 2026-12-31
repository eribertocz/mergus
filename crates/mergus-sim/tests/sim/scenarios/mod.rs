//! The simulation scenarios of the campaign (MG-REQ-0198, MG-REQ-0119, MG-REQ-0127,
//! MG-REQ-0135): INV-01 (MG-REQ-0140), the failure semantics of every stage (MG-REQ-0706),
//! INV-08 (MG-REQ-0147), INV-05 (MG-REQ-0144), no mixed versions at any level (MG-REQ-0525),
//! INV-03 (MG-REQ-0142), INV-09 (MG-REQ-0148) and INV-10 (MG-REQ-0149); and MG-REQ-0102, a
//! reader polling the pointer during a publication that fails at each step of stage 6.
//!
//! Each is a seeded scenario: the seed draws its runs and the faults of MG-REQ-0161 they meet
//! (a crash at a crash point the scenario lists, a DuckLake catalog error, a failed step,
//! concurrent writers and readers interleaved call by call). Gold is published through the
//! DuckLake adapter on the real database ([`lake`], MG-REQ-0128); the catalog is on the
//! simulated file system, which drops what was not on the disk when a run crashes
//! (MG-REQ-0118).
//!
//! `cargo xtask simulation` chooses the seeds through the environment:
//! `MERGUS_SIMULATION_FIRST_SEED` and `MERGUS_SIMULATION_SEEDS` (by default 16 seeds from 0),
//! and `MERGUS_SIMULATION_COMMIT`, the commit named in the replay command of a failure. Each
//! scenario prints the lines of its coverage (MG-REQ-0129.3).

#[cfg(test)]
mod adapter;
#[cfg(test)]
mod chains;
#[cfg(test)]
mod connection;
#[cfg(test)]
mod determinism;
#[cfg(test)]
mod failures;
#[cfg(test)]
mod files;
#[cfg(test)]
mod lake;
#[cfg(test)]
mod objects;
#[cfg(test)]
mod one_transaction;
#[cfg(test)]
mod pointer;
#[cfg(test)]
mod readers;
#[cfg(test)]
mod secrets;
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

use mergus_sim::{Coverage, CrashPoint, Scenario, Simulator, Violation, run_seeds};

/// The seeds of a plain `cargo test`.
const DEFAULT_SEEDS: u64 = 16;

/// What a scenario declares: its name in the report, its crash points and the invariants it
/// checks.
pub struct Campaign {
    pub name: &'static str,
    pub points: &'static [CrashPoint],
    pub invariants: &'static [&'static str],
}

/// The crash points of a publication: the writes of the catalog on the file system and the
/// statements of gold.
pub const PUBLICATION: [CrashPoint; 6] = [
    CrashPoint::FileWrite,
    CrashPoint::FileRename,
    CrashPoint::FileCreateDirectory,
    CrashPoint::FileRemove,
    CrashPoint::DatabaseExecute,
    CrashPoint::DatabaseCommit,
];

/// Runs the seeds `cargo xtask simulation` chooses of `scenario`, then prints the lines of
/// its coverage; fails on the first seed that breaks an invariant, with its minimal case and
/// its replay command.
///
/// # Panics
///
/// Panics on the first seed that breaks an invariant, or when the seeds overflow.
#[cfg(test)]
pub fn simulate<S>(campaign: &Campaign, scenario: S)
where
    S: Scenario + Sync,
    S::Step: Send,
{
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
    let mut coverage = Coverage::new(campaign.name, campaign.points, campaign.invariants);
    if let Err(failure) = run_seeds(&simulator, &mut coverage, first, seeds) {
        panic!(
            "{}\nreplay: {}",
            failure.message,
            replay_command(failure.seed)
        );
    }
    for line in coverage.lines() {
        println!("{line}");
    }
    println!(
        "simulation: {}: seeds {first}..{} passed",
        campaign.name,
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
