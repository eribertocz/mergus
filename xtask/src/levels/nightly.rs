//! What `.github/workflows/nightly.yml` must run (MG-REQ-0107).

use std::collections::BTreeSet;

use crate::release_trigger::yaml::{self, Node};

/// The seconds each fuzz target runs (MG-REQ-0158).
const FUZZ_SECONDS: u64 = 600;

/// The cases of each property test (MG-REQ-0157).
const PROPERTY_CASES: u64 = 10_000;

/// The seeds of the simulation campaign.
const SEEDS: u64 = 100_000;

/// The command of each part, as one line of a `run` holds it.
const COMMANDS: [(&str, &str); 6] = [
    ("the full mutation set", "cargo mutants --workspace"),
    // MG-REQ-0108.
    ("the reproducible build", "cargo xtask reproducible-build"),
    (
        "every differential pair",
        "cargo test --locked --package mergus-sim --test sim -- differential::",
    ),
    (
        "the end-to-end tests with containers",
        "cargo test --locked --package mergus-cli --test cli -- containers::",
    ),
    // Without it, the tests with containers are skipped.
    ("the database of those tests", "MERGUS_E2E_POSTGRES: "),
    (
        "every property test",
        "cargo test --locked --workspace --tests -- mg_req_0157",
    ),
];

/// The problems of the workflow `text`, the fuzz targets being `targets`.
pub(crate) fn problems(text: &str, targets: &BTreeSet<String>) -> Vec<String> {
    let root = match yaml::parse(text) {
        Ok(root) => root,
        Err(error) => return vec![format!("nightly.yml cannot be read as YAML: {error}")],
    };
    let mut problems = Vec::new();
    let mut fail = |what: String| problems.push(format!("MG-REQ-0107: nightly.yml {what}"));
    if !daily(&root) {
        fail("has no `schedule` with a cron that fires every day".to_owned());
    }
    if text.contains("continue-on-error: true") {
        fail("lets a job fail with `continue-on-error`".to_owned());
    }
    if let Some(line) = text.lines().find(|line| breaks_yaml(line)) {
        // GitHub then refuses the whole file, and no night runs.
        fail(format!("is not YAML: quote the value of `{}`", line.trim()));
    }
    let commands: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .collect();
    let runs = |command: &str| commands.iter().any(|line| line.contains(command));
    for (part, command) in COMMANDS {
        if !runs(command) {
            fail(format!("does not run {part}: `{command}`"));
        }
    }
    for what in shards(&root, &commands) {
        fail(what);
    }
    let fuzzed: BTreeSet<String> = matrix(&root, "fuzz", "target").into_iter().collect();
    for target in targets.symmetric_difference(&fuzzed) {
        fail(format!(
            "and fuzz/Cargo.toml do not both have the fuzz target `{target}`"
        ));
    }
    for what in amounts(&root, &commands) {
        fail(what);
    }
    problems
}

/// The shards of the mutants that are not run, or whose score is not compared (MG-REQ-0159).
fn shards(root: &Node, commands: &[&str]) -> Vec<String> {
    let count = matrix(root, "mutation", "shard").len();
    let mut problems = Vec::new();
    let shard = format!("--shard \"$SHARD/{count}\"");
    if count > 0 && !commands.iter().any(|line| line.contains(&shard)) {
        problems.push(format!("does not run the {count} shards of the mutants"));
    }
    let score = "cargo xtask mutation --score target/mutation --shards ";
    if number_after(commands, score) != u64::try_from(count).ok() {
        problems.push(format!(
            "does not compare the score of the {count} shards with the floor"
        ));
    }
    problems
}

/// Whether the value of a `run` in one line, without quotes, holds a `:` that YAML reads as a
/// key: at its end or before a space.
fn breaks_yaml(line: &str) -> bool {
    let command = line.trim_start().trim_start_matches("- ");
    command.strip_prefix("run: ").is_some_and(|value| {
        let quoted = value.starts_with(['"', '\'', '|', '>']);
        !quoted && (value.trim_end().ends_with(':') || value.contains(": "))
    })
}

/// What the workflow runs less of than its rules ask for: seconds, cases or seeds.
fn amounts(root: &Node, commands: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    if number_after(commands, "-max_total_time=") != Some(FUZZ_SECONDS) {
        problems.push(format!("does not fuzz each target {FUZZ_SECONDS} seconds"));
    }
    if number_after(commands, "PROPTEST_CASES: ") != Some(PROPERTY_CASES) {
        problems.push(format!(
            "does not run {PROPERTY_CASES} cases per property test"
        ));
    }
    let parts = matrix(root, "simulation", "part");
    let distinct = parts.iter().collect::<BTreeSet<_>>().len();
    let each = number_after(commands, "cargo xtask simulation --seeds ").unwrap_or_default();
    let seeds = each * u64::try_from(distinct).unwrap_or_default();
    if seeds < SEEDS {
        problems.push(format!("simulates {seeds} seeds, not {SEEDS}"));
    }
    problems
}

/// Whether a cron of `on.schedule` fires every day: its last three fields are `*`.
fn daily(root: &Node) -> bool {
    let schedule = root.get("on").and_then(|on| on.get("schedule"));
    let Some(Node::List(entries)) = schedule else {
        return false;
    };
    entries
        .iter()
        .filter_map(|entry| entry.get("cron").and_then(Node::as_str))
        .any(|cron| cron.split(' ').skip(2).eq(["*", "*", "*"]))
}

/// The values of `key` in the matrix of the job `job`.
fn matrix(root: &Node, job: &str, key: &str) -> Vec<String> {
    let values = root
        .get("jobs")
        .and_then(|jobs| jobs.get(job)?.get("strategy")?.get("matrix")?.get(key));
    match values {
        Some(Node::List(values)) => values
            .iter()
            .filter_map(Node::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// The number that follows `prefix` in the first line that has it.
fn number_after(lines: &[&str], prefix: &str) -> Option<u64> {
    let line = lines.iter().find_map(|line| line.split_once(prefix))?;
    let digits = line.1.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok()
}
