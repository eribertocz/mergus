//! `cargo xtask ci --part <part>`: one part of `cargo xtask ci`, so that CI runs the parts as
//! parallel jobs on each system and the slowest job, not the sum of the steps, sets the time
//! (MG-REQ-0166).
//!
//! Together the parts run every step of [`STEPS`], with the same arguments:
//!
//! - `checks`: every step but `test`, `simulation` and `traceability`, in order;
//! - `test-units`, `test-binaries`, `test-others`: the `test` step split by target. The
//!   unit tests of every library and binary, the integration tests of the packages that have a
//!   binary, and the other integration tests. Each part keeps `--workspace`, so Cargo resolves
//!   the same features as the whole step, and together they select exactly `--all-targets`;
//! - `simulation-1` to `simulation-3`: the `simulation` step split by scenario, each with the
//!   seeds of a pull request. CI starts them only once every `test-*` part of the same system
//!   has passed, so the simulation still runs after the tests (MG-REQ-0198);
//! - `traceability`: the `traceability` step.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use crate::ci::{STEPS, TEST, announce, run_step};
use crate::failure::Failure;
use crate::json::Json;
use crate::simulation::{SCENARIOS, Scenario};
use crate::{cargo, simulation};

/// The parts, as CI's jobs name them.
pub(crate) const PARTS: [&str; 8] = [
    "checks",
    "test-units",
    "test-binaries",
    "test-others",
    "simulation-1",
    "simulation-2",
    "simulation-3",
    "traceability",
];

/// The steps that a part of their own runs instead of `checks`.
const SPLIT_STEPS: [&str; 3] = ["test", "simulation", "traceability"];

/// The scenarios of each simulation part, as indexes into [`SCENARIOS`]. The failure stages
/// take as long as the other scenarios together, so they have a part of their own.
const SIMULATION_PARTS: [(&str, &[usize]); 3] = [
    ("simulation-1", &[2]),
    ("simulation-2", &[0, 3, 4]),
    ("simulation-3", &[1, 5, 6]),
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
        announce(part);
        return simulation::run_pull_request(&scenarios(indexes)?).map(|()| ExitCode::SUCCESS);
    }
    match part {
        "checks" => {
            for step in checks() {
                announce(step);
                let status = run_step(root, step)?;
                if status != ExitCode::SUCCESS {
                    return Ok(status);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "traceability" => {
            announce(part);
            run_step(root, part)
        }
        "test-units" | "test-binaries" | "test-others" => {
            announce(part);
            let selection = match part {
                "test-units" => UNIT_TARGETS.map(str::to_owned).to_vec(),
                _ => {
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
                }
            };
            run_tests(root, &selection)
        }
        _ => Err(Failure::new(format!(
            "unknown part `{part}`; usage: cargo xtask ci [--part <{}>]",
            PARTS.join("|")
        ))),
    }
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
mod tests {
    use std::collections::BTreeSet;

    use super::{
        IntegrationTest, PARTS, SIMULATION_PARTS, SPLIT_STEPS, UNIT_TARGETS, checks,
        integration_tests, parse_tests, split,
    };
    use crate::ci::{STEPS, TEST};
    use crate::simulation::SCENARIOS;
    use crate::workspace;

    /// The systems of CI, as the prefixes of their job IDs.
    const SYSTEMS: [&str; 3] = ["ubuntu", "macos", "windows"];

    /// The lines of the job `id` of `ci.yml`, up to the next job.
    fn job(workflow: &str, id: &str) -> Vec<String> {
        workflow
            .lines()
            .skip_while(|line| *line != format!("  {id}:"))
            .skip(1)
            .take_while(|line| line.is_empty() || line.starts_with("    "))
            .map(str::to_owned)
            .collect()
    }

    fn workflow() -> String {
        let root = workspace::root().unwrap();
        workspace::read(&root.join(".github").join("workflows").join("ci.yml")).unwrap()
    }

    /// The parts of a matrix written `part: [a, b]` in `lines`.
    fn matrix_parts(lines: &[String]) -> Vec<String> {
        let line = lines
            .iter()
            .find_map(|line| line.trim().strip_prefix("part: ["))
            .unwrap();
        line.trim_end_matches(']')
            .split(", ")
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn mg_req_0166_the_parts_run_every_step_once() {
        let mut run: Vec<&str> = checks().chain(SPLIT_STEPS).collect();
        run.sort_unstable();
        let mut steps = STEPS.to_vec();
        steps.sort_unstable();
        assert_eq!(run, steps);
        assert!(checks().eq(STEPS.into_iter().filter(|step| !SPLIT_STEPS.contains(step))));
        assert_eq!(PARTS.first(), Some(&"checks"));
        assert_eq!(PARTS.last(), Some(&"traceability"));
        let simulated: Vec<usize> = SIMULATION_PARTS
            .iter()
            .flat_map(|(_, indexes)| indexes.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let count: usize = SIMULATION_PARTS.iter().map(|(_, i)| i.len()).sum();
        assert_eq!(simulated, (0..SCENARIOS.len()).collect::<Vec<_>>());
        assert_eq!(count, SCENARIOS.len());
        for (name, _) in SIMULATION_PARTS {
            assert!(PARTS.contains(&name), "`{name}` is not a part");
        }
    }

    #[test]
    fn mg_req_0166_the_test_parts_select_every_target_once() {
        assert!(TEST.contains(&"--all-targets") && TEST.contains(&"--workspace"));
        assert_eq!(UNIT_TARGETS, ["--lib", "--bins", "--benches", "--examples"]);
        let root = workspace::root().unwrap();
        let tests = integration_tests(&root).unwrap();
        let (binaries, others) = split(&tests);
        assert!(binaries.contains(&"demo_run".to_owned()));
        assert!(others.contains(&"invariants".to_owned()));
        let mut selected: Vec<String> = binaries.iter().chain(&others).cloned().collect();
        selected.sort();
        let all: Vec<String> = tests
            .iter()
            .map(|test| test.name.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(selected, all);
    }

    #[test]
    fn mg_req_0166_a_shared_test_name_goes_to_the_binaries() {
        let text = r#"{"packages": [
            {"targets": [{"name": "cli", "kind": ["bin"]}, {"name": "run", "kind": ["test"]},
                         {"name": "common", "kind": ["test"]}]},
            {"targets": [{"name": "lib", "kind": ["lib"]}, {"name": "common", "kind": ["test"]},
                         {"name": "store", "kind": ["test"]}]}
        ]}"#;
        let tests = parse_tests(text).unwrap();
        assert_eq!(
            tests[0],
            IntegrationTest {
                name: "run".to_owned(),
                binary_package: true
            }
        );
        assert_eq!(
            split(&tests),
            (
                vec!["common".to_owned(), "run".to_owned()],
                vec!["store".to_owned()]
            )
        );
    }

    /// The steps of a job, without their comments.
    fn steps(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .skip_while(|line| *line != "    steps:")
            .filter(|line| !line.trim_start().starts_with("# "))
            .cloned()
            .collect()
    }

    #[test]
    fn mg_req_0166_ci_runs_every_part_on_each_system() {
        let workflow = workflow();
        let reference = steps(&job(&workflow, "ubuntu-checks"));
        assert!(reference.contains(&"        run: cargo xtask ci --part \"$PART\"".to_owned()));
        for system in SYSTEMS {
            let mut parts = Vec::new();
            for kind in ["checks", "tests", "simulation"] {
                let id = format!("{system}-{kind}");
                let lines = job(&workflow, &id);
                assert!(
                    lines.contains(&format!("    runs-on: {system}-latest")),
                    "`{id}` runs elsewhere"
                );
                assert!(lines.contains(&format!(
                    "    name: ci part ({system}-latest, ${{{{ matrix.part }}}})"
                )));
                assert_eq!(steps(&lines), reference, "`{id}` has other steps");
                parts.extend(matrix_parts(&lines));
            }
            parts.sort();
            let mut expected: Vec<String> = PARTS.map(str::to_owned).to_vec();
            expected.sort();
            assert_eq!(parts, expected, "{system}");
        }
    }

    #[test]
    fn mg_req_0198_the_simulation_waits_for_the_tests_of_its_system() {
        let workflow = workflow();
        for system in SYSTEMS {
            let lines = job(&workflow, &format!("{system}-simulation"));
            assert!(lines.contains(&format!("    needs: {system}-tests")));
            let tests = job(&workflow, &format!("{system}-tests"));
            assert!(!tests.iter().any(|line| line.contains("simulation")));
        }
    }

    #[test]
    fn mg_req_0166_each_required_check_passes_only_when_its_parts_pass() {
        let workflow = workflow();
        for system in SYSTEMS {
            let lines = job(&workflow, &format!("ci-{system}"));
            assert!(lines.contains(&format!("    name: ci ({system}-latest)")));
            assert!(lines.contains(&"    if: always()".to_owned()));
            assert!(lines.contains(&format!(
                "    needs: [{system}-checks, {system}-tests, {system}-simulation]"
            )));
        }
        assert!(workflow.contains(
            "          RESULTS: ${{ join(needs.*.result, ' ') }}\n        run: |\n          \
             for result in $RESULTS; do\n            if [ \"$result\" != success ]; then"
        ));
    }
}
