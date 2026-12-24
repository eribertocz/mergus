//! The campaign of the simulation scenarios of `mergus-load` and
//! `mergus-schedule` that publish no gold
//! (MG-REQ-0198, MG-REQ-0129.3): each runs the seeds `cargo xtask simulation` chooses through
//! the environment, `MERGUS_SIMULATION_FIRST_SEED` and `MERGUS_SIMULATION_SEEDS` (by default
//! 16 seeds from 0), and prints the lines of its coverage; a failure names its replay command,
//! with `MERGUS_SIMULATION_COMMIT`.

use mergus_sim::{Coverage, CrashPoint, Scenario, Simulator, run_seeds};

/// The seeds of a plain `cargo test`.
const DEFAULT_SEEDS: u64 = 16;

/// What a scenario declares: its name in the report, its crash points and the invariants it
/// checks.
pub struct Campaign {
    pub name: &'static str,
    pub points: &'static [CrashPoint],
    pub invariants: &'static [&'static str],
}

/// Runs the seeds `cargo xtask simulation` chooses of `scenario`, `regressions` first, then
/// prints the lines of its coverage; fails on the first seed that breaks an invariant, with
/// its minimal case and its replay command.
///
/// # Panics
///
/// Panics on the first seed that breaks an invariant.
#[cfg(test)]
pub fn simulate<S>(campaign: &Campaign, scenario: S, regressions: &[u64])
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
    let regressions = regressions.iter().filter(|_| seeds != 1);
    for &seed in regressions {
        if let Err(failure) = run_seeds(&simulator, &mut coverage, seed, 1) {
            panic!("{}\nreplay: {}", failure.message, replay_command(seed));
        }
    }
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
        first.saturating_add(seeds)
    );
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
pub fn replay_command(seed: u64) -> String {
    let commit = std::env::var("MERGUS_SIMULATION_COMMIT")
        .map_or_else(|_| String::new(), |sha| format!(" --commit {sha}"));
    format!("cargo xtask simulation --seed {seed}{commit}")
}
