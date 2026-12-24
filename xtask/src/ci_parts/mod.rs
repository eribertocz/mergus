//! `cargo xtask ci --part <part>`: one part of `cargo xtask ci`, so that CI runs the parts as
//! parallel jobs on Linux and the slowest job, not the sum of the steps, sets the time
//! (MG-REQ-0166). macOS and Windows run `cargo xtask ci` in one job each (MG-REQ-0136).
//!
//! Together the parts run every step of [`STEPS`], with the same arguments:
//!
//! - `checks`: every step but `test`, `simulation` and `traceability`, in order;
//! - `test-units`, `test-binaries`, `test-others`: the `test` step split by target. The
//!   unit tests of every library and binary with the doctests, the integration tests of the packages that have a
//!   binary, and the other integration tests. Each part keeps `--workspace`, so Cargo resolves
//!   the same features as the whole step, and together they select exactly `--all-targets`;
//! - `simulation-1` to `simulation-5`: the `simulation` step split by scenario, each with the
//!   seeds of a pull request. CI starts them only once every `test-*` part has passed, so the simulation still runs after the tests (MG-REQ-0198);
//! - `traceability`: the `traceability` step.
//!
//! Outside the parts, `all-but-simulation` runs every step of [`STEPS`] but `simulation`, in
//! order: on a pull request macOS and Windows run it, since the simulation runs on Linux only
//! (MG-REQ-0136.9).

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use crate::ci::{DOCTESTS, STEPS, TEST, run_step};
use crate::failure::Failure;
use crate::json::Json;
use crate::simulation::{SCENARIOS, Scenario};
use crate::{cargo, print, simulation};

/// The parts, as CI's jobs name them.
pub(crate) const PARTS: [&str; 10] = [
    "checks",
    "test-units",
    "test-binaries",
    "test-others",
    "simulation-1",
    "simulation-2",
    "simulation-3",
    "simulation-4",
    "simulation-5",
    "traceability",
];

/// The run of macOS and Windows on a pull request: every step but `simulation` (MG-REQ-0136.9).
pub(crate) const ALL_BUT_SIMULATION: &str = "all-but-simulation";

/// The steps that a part of their own runs instead of `checks`.
const SPLIT_STEPS: [&str; 3] = ["test", "simulation", "traceability"];

/// The scenarios of each simulation part, as indexes into [`SCENARIOS`], balanced by the
/// time of their 1,000 seeds on the real DuckDB (MG-REQ-0128): the two scenarios of readers
/// have a part each.
const SIMULATION_PARTS: [(&str, &[usize]); 5] = [
    ("simulation-1", &[7]),
    ("simulation-2", &[6]),
    ("simulation-3", &[9, 4, 0, 11]),
    ("simulation-4", &[3, 1, 5]),
    ("simulation-5", &[10, 8, 2]),
];

/// The targets the unit-test part selects: every target but the integration tests.
const UNIT_TARGETS: [&str; 4] = ["--lib", "--bins", "--benches", "--examples"];

/// One integration-test target of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IntegrationTest {
    /// The target name, as `cargo test --test` takes it.
    pub(crate) name: String,
    /// Whether its package has a binary target, which its tests may run.
    pub(crate) binary_package: bool,
}

/// Runs one part.
///
/// # Errors
///
/// Fails when the part is unknown, or with the failure of the step that fails.
pub(crate) fn run(root: &Path, part: &str) -> Result<ExitCode, Failure> {
    if let Some((_, indexes)) = SIMULATION_PARTS.iter().find(|(name, _)| *name == part) {
        print::note(&format!("ci: {part}"));
        return simulation::run_pull_request(&scenarios(indexes)?).map(|()| ExitCode::SUCCESS);
    }
    match part {
        "checks" => run_steps(root, checks()),
        ALL_BUT_SIMULATION => run_steps(root, all_but_simulation()),
        "traceability" => {
            print::note(&format!("ci: {part}"));
            run_step(root, part)
        }
        "test-units" | "test-binaries" | "test-others" => {
            print::note(&format!("ci: {part}"));
            test_part(root, part)
        }
        _ => Err(Failure::new(format!(
            "unknown part `{part}`; usage: cargo xtask ci [--part <{}|{ALL_BUT_SIMULATION}>]",
            PARTS.join("|")
        ))),
    }
}

/// Runs `steps` in order and stops at the first that fails.
///
/// # Errors
///
/// Fails with the failure of the first step that fails or cannot run.
fn run_steps(root: &Path, steps: impl Iterator<Item = &'static str>) -> Result<ExitCode, Failure> {
    for step in steps {
        print::note(&format!("ci: {step}"));
        let status = run_step(root, step)?;
        if status != ExitCode::SUCCESS {
            return Ok(status);
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The steps of [`ALL_BUT_SIMULATION`], in the order of [`STEPS`].
pub(crate) fn all_but_simulation() -> impl Iterator<Item = &'static str> {
    STEPS.into_iter().filter(|step| *step != "simulation")
}

/// Runs the test part `part`; `test-units` also runs the doctests.
///
/// # Errors
///
/// Fails if the workspace cannot be read or Cargo fails.
fn test_part(root: &Path, part: &str) -> Result<ExitCode, Failure> {
    let selection = if part == "test-units" {
        UNIT_TARGETS.map(str::to_owned).to_vec()
    } else {
        let (binaries, others) = split(&integration_tests(root)?);
        let names = if part == "test-binaries" {
            binaries
        } else {
            others
        };
        names
            .into_iter()
            .flat_map(|name| ["--test".to_owned(), name])
            .collect()
    };
    run_tests(root, &selection)?;
    if part == "test-units" {
        cargo::run(root, &DOCTESTS, &[])?;
    }
    Ok(ExitCode::SUCCESS)
}

/// The steps of the `checks` part, in the order of [`STEPS`].
pub(crate) fn checks() -> impl Iterator<Item = &'static str> {
    STEPS.into_iter().filter(|step| !SPLIT_STEPS.contains(step))
}

/// The scenarios at `indexes`.
///
/// # Errors
///
/// Fails if an index is past the last scenario.
fn scenarios(indexes: &[usize]) -> Result<Vec<Scenario>, Failure> {
    indexes
        .iter()
        .map(|index| {
            SCENARIOS
                .get(*index)
                .copied()
                .ok_or_else(|| Failure::new(format!("no simulation scenario {index}")))
        })
        .collect()
}

/// Runs the `test` step's command with `--all-targets` replaced by `selection`. A part with no
/// target selects nothing and passes.
///
/// # Errors
///
/// Fails if Cargo fails.
fn run_tests(root: &Path, selection: &[String]) -> Result<ExitCode, Failure> {
    if selection.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    let mut args: Vec<&str> = TEST
        .into_iter()
        .filter(|arg| *arg != "--all-targets")
        .collect();
    args.extend(selection.iter().map(String::as_str));
    cargo::run(root, &args, &[]).map(|()| ExitCode::SUCCESS)
}

/// Splits the integration-test names into those of packages with a binary and the others. A
/// name both kinds of package use goes to the first, where `--workspace --test <name>` runs
/// every target of that name; so no name is in both.
pub(crate) fn split(tests: &[IntegrationTest]) -> (Vec<String>, Vec<String>) {
    let binaries: BTreeSet<String> = tests
        .iter()
        .filter(|test| test.binary_package)
        .map(|test| test.name.clone())
        .collect();
    let others: BTreeSet<String> = tests
        .iter()
        .map(|test| test.name.clone())
        .filter(|name| !binaries.contains(name))
        .collect();
    (binaries.into_iter().collect(), others.into_iter().collect())
}

/// The integration tests of the workspace, from `cargo metadata`.
///
/// # Errors
///
/// Fails if Cargo fails or its output is not the expected JSON.
pub(crate) fn integration_tests(root: &Path) -> Result<Vec<IntegrationTest>, Failure> {
    let args = ["metadata", "--format-version", "1", "--no-deps", "--locked"];
    parse_tests(&cargo::output(root, &args)?)
}

/// Reads the integration tests from the JSON of `cargo metadata --no-deps`.
///
/// # Errors
///
/// Fails if the text is not JSON or lacks the packages or their targets.
pub(crate) fn parse_tests(text: &str) -> Result<Vec<IntegrationTest>, Failure> {
    let json = Json::parse(text)?;
    let packages = json
        .get("packages")
        .ok_or_else(|| Failure::new("`cargo metadata` printed no packages"))?;
    let mut tests = Vec::new();
    for package in packages.items() {
        let targets = package
            .get("targets")
            .ok_or_else(|| Failure::new("a package of `cargo metadata` has no targets"))?
            .items();
        let has_kind = |target: &Json, wanted: &str| {
            target
                .get("kind")
                .is_some_and(|kinds| kinds.items().iter().any(|k| k.as_str() == Some(wanted)))
        };
        let binary_package = targets.iter().any(|target| has_kind(target, "bin"));
        for target in targets.iter().filter(|target| has_kind(target, "test")) {
            let name = target
                .get("name")
                .and_then(Json::as_str)
                .ok_or_else(|| Failure::new("a target of `cargo metadata` has no name"))?;
            tests.push(IntegrationTest {
                name: name.to_owned(),
                binary_package,
            });
        }
    }
    Ok(tests)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_runners;
