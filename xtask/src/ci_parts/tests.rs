//! Tests of `cargo xtask ci --part` and of the jobs of `ci.yml` that run the parts.

use std::collections::BTreeSet;

use super::{
    IntegrationTest, PARTS, SIMULATION_PARTS, SPLIT_STEPS, UNIT_TARGETS, checks, integration_tests,
    parse_tests, split,
};
use crate::ci::{DOCTESTS, STEPS, TEST};
use crate::simulation::SCENARIOS;
use crate::workspace;

/// The system whose checks run as parallel parts, as the prefix of its job IDs (MG-REQ-0136).
const SYSTEM: &str = "ubuntu";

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
    assert_eq!(
        TEST,
        ["nextest", "run", "--workspace", "--all-targets", "--locked"]
    );
    assert_eq!(DOCTESTS, ["test", "--workspace", "--doc", "--locked"]);
    assert_eq!(UNIT_TARGETS, ["--lib", "--bins", "--benches", "--examples"]);
    let root = workspace::root().unwrap();
    let tests = integration_tests(&root).unwrap();
    let (binaries, others) = split(&tests);
    assert!(binaries.contains(&"cli".to_owned()));
    for library in ["load", "publish", "cycle", "schedule"] {
        assert!(others.contains(&library.to_owned()), "{library}");
    }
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

/// The steps of a job.
fn steps(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .skip_while(|line| *line != "    steps:")
        .filter(|line| !line.is_empty())
        .cloned()
        .collect()
}

/// The steps every job of parts has: check out, then the action that runs the part.
const PART_STEPS: [&str; 9] = [
    "    steps:",
    "      - name: Check out",
    "        uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1",
    "        with:",
    "          persist-credentials: false",
    "      - name: Run the part",
    "        uses: ./.github/actions/ci-part",
    "        with:",
    "          part: ${{ matrix.part }}",
];

/// The action that runs a part.
fn action() -> String {
    let root = workspace::root().unwrap();
    let path = root
        .join(".github")
        .join("actions")
        .join("ci-part")
        .join("action.yml");
    workspace::read(&path).unwrap()
}

#[test]
fn mg_req_0166_the_action_runs_the_part_in_bash_on_every_system() {
    let action = action();
    assert!(action.contains(
        "      shell: bash\n      run: |\n        if [ \"$PART\" = all ]; then\n          \
         cargo xtask ci\n        else\n          cargo xtask ci --part \"$PART\"\n        fi\n      \
         env:\n        PART: ${{ inputs.part }}\n"
    ));
    let runs = action
        .lines()
        .filter(|line| line.starts_with("      run:"))
        .count();
    let shells = action
        .lines()
        .filter(|line| *line == "      shell: bash")
        .count();
    assert_eq!(runs, shells, "a step of the action runs in another shell");
}

#[test]
fn mg_req_0136_a_spec_branch_builds_nothing_but_runs_the_spec_check() {
    let action = action();
    let steps: Vec<&str> = action.split("\n    - name: ").skip(1).collect();
    assert!(steps[0].starts_with("Decide whether the job builds\n"));
    assert!(steps[0].contains("          spec/*) echo \"build=false\" >> \"$GITHUB_OUTPUT\" ;;"));
    assert!(steps[1].starts_with("Run the spec check\n"));
    assert!(
        steps[1]
            .contains("      if: steps.mode.outputs.build != 'true' && inputs.part == 'checks'\n")
    );
    assert!(steps[1].contains("      run: python3 -I scripts/spec_tool.py check"));
    for step in &steps[2..] {
        let gated = step.contains("      if: steps.mode.outputs.build == 'true'\n")
            || step.contains("steps.duckdb-extensions");
        assert!(gated, "a step builds on a spec branch: {step}");
    }
    let workflow = workflow();
    assert!(!workflow.contains("\n    paths:") && !workflow.contains("\n    paths-ignore:"));
    assert!(workflow.contains(
        "concurrency:\n  group: ${{ github.workflow }}-${{ github.ref }}\n  \
         cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n"
    ));
}

#[test]
fn mg_req_0166_ci_runs_every_part_on_linux() {
    let workflow = workflow();
    let reference: Vec<String> = PART_STEPS.map(str::to_owned).to_vec();
    let mut parts = Vec::new();
    for kind in ["checks", "tests", "simulation"] {
        let id = format!("{SYSTEM}-{kind}");
        let lines = job(&workflow, &id);
        assert!(
            lines.contains(&format!("    runs-on: {SYSTEM}-latest")),
            "`{id}` runs elsewhere"
        );
        assert!(lines.contains(&format!(
            "    name: ci part ({SYSTEM}-latest, ${{{{ matrix.part }}}})"
        )));
        assert_eq!(steps(&lines), reference, "`{id}` has other steps");
        parts.extend(matrix_parts(&lines));
    }
    parts.sort();
    let mut expected: Vec<String> = PARTS.map(str::to_owned).to_vec();
    expected.sort();
    assert_eq!(parts, expected);
}

#[test]
fn mg_req_0136_macos_and_windows_run_every_step_in_one_job() {
    let workflow = workflow();
    let lines = job(&workflow, "ci-single");
    for line in [
        "    name: ci (${{ matrix.os }})",
        "    runs-on: ${{ matrix.os }}",
        "        os: [macos-latest, windows-latest]",
        "        uses: ./.github/actions/ci-part",
        "          part: ${{ github.event_name == 'pull_request' && 'all-but-simulation' || 'all' }}",
    ] {
        assert!(
            lines.contains(&line.to_owned()),
            "`ci-single` lacks `{line}`"
        );
    }
}

#[test]
fn mg_req_0198_the_simulation_waits_for_the_tests() {
    let workflow = workflow();
    let lines = job(&workflow, &format!("{SYSTEM}-simulation"));
    assert!(lines.contains(&format!("    needs: {SYSTEM}-tests")));
    let tests = job(&workflow, &format!("{SYSTEM}-tests"));
    assert!(!tests.iter().any(|line| line.contains("simulation")));
}

#[test]
fn mg_req_0166_the_linux_check_passes_only_when_its_parts_pass() {
    let workflow = workflow();
    let lines = job(&workflow, &format!("ci-{SYSTEM}"));
    assert!(lines.contains(&format!("    name: ci ({SYSTEM}-latest)")));
    assert!(lines.contains(&"    if: always()".to_owned()));
    // MG-REQ-1727: the slow checks block through this job too.
    assert!(lines.contains(&format!(
        "    needs: [{SYSTEM}-checks, {SYSTEM}-tests, {SYSTEM}-simulation, coverage, mutation, \
         reproducible-build, semver-checks, ui, ui-embedded, musl, fuzz-build]"
    )));
    // A job that `if` skips is not a success, so what has nothing to check skips its steps.
    for id in [
        "coverage",
        "mutation",
        "reproducible-build",
        "semver-checks",
        "benchmarks",
        "ui",
        "ui-embedded",
        "musl",
        "fuzz-build",
    ] {
        let lines = job(&workflow, id);
        assert!(!lines.is_empty(), "no job `{id}`");
        assert!(
            !lines.iter().any(|line| line.starts_with("    if:")),
            "{id}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains("!startsWith(github.head_ref, 'spec/')")),
            "`{id}` builds on a `spec/` branch"
        );
    }
    assert!(workflow.contains(
        "          RESULTS: ${{ join(needs.*.result, ' ') }}\n        run: |\n          \
         for result in $RESULTS; do\n            if [ \"$result\" != success ]; then"
    ));
}

#[test]
fn mg_req_0136_a_new_push_cancels_the_older_guard_run() {
    let root = workspace::root().unwrap();
    let path = root.join(".github").join("workflows").join("guards.yml");
    let guards = workspace::read(&path).unwrap();
    assert!(guards.contains(
        "concurrency:\n  group: ${{ github.workflow }}-${{ github.event_name }}-${{ \
         github.event.pull_request.number || github.event.issue.number }}\n  \
         cancel-in-progress: ${{ github.event_name == 'pull_request_target' }}\n"
    ));
}
