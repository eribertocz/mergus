// size: the scenarios of the campaign, their run, and the checks of what they print, in one command
//! `cargo xtask simulation`: the invariants under `mergus-sim` (MG-REQ-0198).
//!
//! The scenarios are tests driven by `mergus_sim::Simulator`; this command chooses their
//! seeds through the environment, runs them with their output shown and reads the lines each
//! prints (MG-REQ-0129.3):
//!
//! - `--seeds <n> [--first <seed>]`: `n` seeds from `first`, by default the number of the
//!   first eight hexadecimal digits of the head commit, as every pull request does with 1,000
//!   (MG-REQ-0198.1, MG-REQ-0129.1); the head is `MERGUS_SIMULATION_HEAD` when CI sets it;
//! - `--seed <seed> [--commit <sha>]`: replays one seed step by step, on the commit that
//!   failed (MG-REQ-0162);
//! - `--first <seed> --minutes <m>`: runs batches of new seeds from `first`, on a release
//!   build, until the scenarios simulated `m` minutes, as each job of the release campaign does
//!   (MG-REQ-0198.2, MG-REQ-0129.2). It reports the next seed, the simulated seconds and the
//!   wall seconds apart.
//!
//! A failing seed fails the command; the scenario prints it with its minimal case and the
//! command that replays it (MG-REQ-0198.3). A run of 1,000 seeds or more fails when a
//! scenario reached fewer crash points than it lists (MG-REQ-0119); a run of every scenario
//! fails on a fault class of MG-REQ-0161 that no scenario injected (MG-REQ-0127) and on an
//! invariant of `architecture/invariants.md` due by the workspace's phase that no scenario
//! checks (MG-REQ-0135).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::failure::Failure;
use crate::workspace;

/// The seeds of a pull request (MG-REQ-0198.1).
pub(crate) const PULL_REQUEST_SEEDS: u64 = 1_000;
/// The seeds of one batch of a campaign.
const BATCH: u64 = 2_000;
/// A group of scenarios run by one test process, as `(package, test target, tests)`. Each
/// crate has one integration test binary, so a test names its module (MG-REQ-0136.9).
pub(crate) type Scenario = (&'static str, &'static str, &'static [&'static str]);
/// The scenarios, each run by a test process of its own; those of `mergus-load` share one.
/// `cargo xtask ci --part` gives them to its simulation parts by index.
pub(crate) const SCENARIOS: [Scenario; 12] = [
    (
        "mergus-load",
        "load",
        &[
            "incremental::simulation::mg_req_0143_resume_is_exactly_once_under_the_simulator",
            "unclassified_pii::mg_req_0146_unclassified_pii_blocked",
        ],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::pointer::mg_req_0140_pointer_advances_only_to_complete_manifest"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::objects::mg_req_0127_object_store_faults_keep_the_pointer_complete"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::failures::mg_req_0706_failure_at_each_stage"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::writers::mg_req_0147_one_concurrent_writer_publishes"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::secrets::mg_req_0145_no_secret_in_any_output_under_the_simulator"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::readers::mg_req_0144_pinned_reader_sees_one_version"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::readers::mg_req_0525_no_mixed_versions_at_any_level"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::determinism::mg_req_0149_identical_outputs_for_identical_inputs"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::tokens::mg_req_0142_tokens_change_only_with_data"],
    ),
    (
        "mergus-sim",
        "sim",
        &["scenarios::chains::mg_req_0148_hash_chains_verify"],
    ),
    (
        "mergus-cycle",
        "cycle",
        &["schedule::simultaneous::mg_req_0735_simultaneous_triggers_fire_together"],
    ),
];

/// The fault classes of MG-REQ-0161, as `mergus_sim::FaultClass` names them.
pub(crate) const FAULT_CLASSES: [&str; 13] = [
    "crash",
    "object-store-error",
    "object-store-latency",
    "object-store-partial-response",
    "object-store-lost-write",
    "ducklake-catalog-error",
    "source-change",
    "source-failure",
    "source-partial-data",
    "clock-jump",
    "clock-skew",
    "concurrent-writers-and-readers",
    "simultaneous-triggers",
];

/// Which seeds to run.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Seeds {
    /// `count` seeds from `first`, or from the head commit's number.
    Range { first: Option<u64>, count: u64 },
    /// One seed, replayed on `commit` when given.
    Replay { seed: u64, commit: Option<String> },
    /// Batches of seeds from `first` until `minutes` are simulated.
    Campaign { first: u64, minutes: u64 },
}

/// Reads the arguments of `cargo xtask simulation`.
///
/// # Errors
///
/// Fails on an unknown flag, a missing or non-numeric value, or a mix of modes.
pub(crate) fn parse(args: &[String]) -> Result<Seeds, Failure> {
    let usage = || {
        Failure::new(
            "usage: cargo xtask simulation (--seeds <n> [--first <seed>] | --seed <seed> \
             [--commit <sha>] | --first <seed> --minutes <m>)",
        )
    };
    let mut values: [Option<&str>; 5] = [None; 5];
    let flags = ["--seeds", "--first", "--seed", "--commit", "--minutes"];
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let index = flags
            .iter()
            .position(|known| known == flag)
            .ok_or_else(usage)?;
        let value = rest.next().ok_or_else(usage)?;
        if values[index].replace(value).is_some() {
            return Err(usage());
        }
    }
    let number = |value: Option<&str>| -> Result<Option<u64>, Failure> {
        value
            .map(|text| text.parse().map_err(|_| usage()))
            .transpose()
    };
    let [seeds, first, seed, commit, minutes] = values;
    match (
        number(seeds)?,
        number(first)?,
        number(seed)?,
        commit,
        number(minutes)?,
    ) {
        (Some(count), first, None, None, None) if count > 0 => Ok(Seeds::Range { first, count }),
        (None, None, Some(seed), commit, None) => Ok(Seeds::Replay {
            seed,
            commit: commit.map(str::to_owned),
        }),
        (None, Some(first), None, None, Some(minutes)) if minutes > 0 => {
            Ok(Seeds::Campaign { first, minutes })
        }
        _ => Err(usage()),
    }
}

/// Runs `cargo xtask simulation`.
///
/// # Errors
///
/// Fails when the arguments are wrong, the commit to replay is not checked out, a seed
/// breaks an invariant, or the coverage misses a crash point, a fault class or an invariant.
pub(crate) fn run(args: &[String]) -> Result<(), Failure> {
    let seeds = parse(args)?;
    let root = workspace::root()?;
    let head = head(&root)?;
    match seeds {
        Seeds::Range { first, count } => {
            let first = first.map_or_else(|| first_seed(&head), Ok)?;
            let report = run_seeds(&root, &head, &SCENARIOS, first, count, false)?;
            check(&root, &report, SCENARIOS.len(), count)
        }
        Seeds::Replay { seed, commit } => {
            if let Some(commit) = commit.filter(|commit| !head.starts_with(commit.as_str())) {
                return Err(Failure::new(format!(
                    "seed {seed} failed on commit {commit}, but {head} is checked out: run \
                     `git checkout {commit}` first"
                )));
            }
            run_seeds(&root, &head, &SCENARIOS, seed, 1, false).map(|_| ())
        }
        Seeds::Campaign { first, minutes } => campaign(&root, &head, first, minutes),
    }
}

/// The first seed of a pull request: the number its head commit's first eight hexadecimal
/// digits form (MG-REQ-0129.1).
///
/// # Errors
///
/// Fails when the commit does not start with eight hexadecimal digits.
pub(crate) fn first_seed(head: &str) -> Result<u64, Failure> {
    head.get(..8)
        .and_then(|digits| u64::from_str_radix(digits, 16).ok())
        .ok_or_else(|| Failure::new(format!("`{head}` is not a commit")))
}

/// Runs batches of seeds from `first` on a release build until the scenarios simulated
/// `minutes`, then reports the simulated time and the wall time apart (MG-REQ-0129.2).
fn campaign(root: &Path, head: &str, first: u64, minutes: u64) -> Result<(), Failure> {
    let started = Instant::now();
    let budget = u128::from(minutes).saturating_mul(60_000);
    let (mut next, mut simulated) = (first, 0_u128);
    while simulated < budget {
        let report = run_seeds(root, head, &SCENARIOS, next, BATCH, true)?;
        if report.simulated == 0 {
            return Err(Failure::new("a batch of the campaign simulated no time"));
        }
        simulated = simulated.saturating_add(report.simulated);
        next = next
            .checked_add(BATCH)
            .ok_or_else(|| Failure::new("the seeds ran past the largest number"))?;
    }
    let (seconds, wall) = (simulated / 1_000, started.elapsed().as_secs());
    say(&format!(
        "simulation: campaign ran seeds {first}..{next}: {seconds} simulated seconds in {wall} \
         seconds"
    ));
    say(&format!("next seed: {next}"));
    say(&format!("simulated seconds: {seconds}"));
    say(&format!("wall seconds: {wall}"));
    Ok(())
}

/// Runs the seeds of a pull request of the given scenarios only: `cargo xtask ci --part`
/// splits the scenarios between parallel jobs (MG-REQ-0166). Each part checks the crash
/// points of its scenarios.
///
/// # Errors
///
/// Fails when the commit cannot be read, a seed breaks an invariant or a scenario reached
/// fewer crash points than it lists.
pub(crate) fn run_pull_request(scenarios: &[Scenario]) -> Result<(), Failure> {
    let root = workspace::root()?;
    let head = head(&root)?;
    let first = first_seed(&head)?;
    let report = run_seeds(&root, &head, scenarios, first, PULL_REQUEST_SEEDS, false)?;
    check(&root, &report, scenarios.len(), PULL_REQUEST_SEEDS)
}

/// What the scenarios of a run printed (MG-REQ-0129.3).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    /// The distinct triples of scenario, crash point and fault class reached.
    triples: BTreeSet<(String, String, String)>,
    /// The crash points each scenario lists and reached.
    points: BTreeMap<String, (u64, u64)>,
    /// The invariants the scenarios check.
    invariants: BTreeSet<String>,
    /// The simulated milliseconds.
    simulated: u128,
}

impl Report {
    /// Reads one line a scenario printed; any other line is left. The test runner may print
    /// the name of the test before the first line of its output, on the same line.
    pub(crate) fn read(&mut self, line: &str) {
        let words: Vec<&str> = line
            .split_whitespace()
            .skip_while(|word| !word.starts_with("simulation-"))
            .collect();
        let owned = |word: &str| word.to_owned();
        match words.as_slice() {
            ["simulation-reached", scenario, point, fault] => {
                self.triples
                    .insert((owned(scenario), owned(point), owned(fault)));
            }
            ["simulation-points", scenario, listed, reached] => {
                let (listed, reached) = (listed.parse(), reached.parse());
                if let (Ok(listed), Ok(reached)) = (listed, reached) {
                    self.points.insert(owned(scenario), (listed, reached));
                }
            }
            ["simulation-invariant", _, invariant] => {
                self.invariants.insert(owned(invariant));
            }
            ["simulation-time", _, milliseconds] => {
                let milliseconds = milliseconds.parse().unwrap_or(0);
                self.simulated = self.simulated.saturating_add(milliseconds);
            }
            _ => {}
        }
    }
}

/// Checks the coverage of a run of `scenarios` groups of scenarios with `count` seeds each,
/// then prints its totals.
///
/// # Errors
///
/// Fails on a scenario that reached fewer crash points than it lists, with 1,000 seeds or
/// more; and, when every scenario ran, on a fault class no scenario injected or a due
/// invariant no scenario checks.
pub(crate) fn check(
    root: &Path,
    report: &Report,
    scenarios: usize,
    count: u64,
) -> Result<(), Failure> {
    let mut missing = Vec::new();
    for (scenario, (listed, reached)) in &report.points {
        if count >= PULL_REQUEST_SEEDS && reached < listed {
            missing.push(format!(
                "{scenario} reached {reached} of its {listed} crash points"
            ));
        }
    }
    let injected: BTreeSet<&str> = report
        .triples
        .iter()
        .map(|(.., fault)| fault.as_str())
        .collect();
    let (listed, reached) = report
        .points
        .values()
        .fold((0, 0), |(l, r), (a, b)| (l + a, r + b));
    say(&format!(
        "simulation: {} distinct triples of scenario, crash point and fault; crash points \
         reached {reached} of {listed}; {} of {} fault classes injected",
        report.triples.len(),
        injected.len(),
        FAULT_CLASSES.len()
    ));
    if scenarios == SCENARIOS.len() {
        let absent = FAULT_CLASSES
            .iter()
            .filter(|class| !injected.contains(*class));
        missing.extend(absent.map(|class| format!("no scenario injects the fault class {class}")));
        let invariants = workspace::read(&root.join("spec/architecture/invariants.md"))?;
        let phase = phase(&workspace::read(&root.join("Cargo.toml"))?)?;
        for due in due_invariants(&invariants, phase) {
            if !report.invariants.contains(&due) {
                missing.push(format!(
                    "no scenario checks the invariant {due}, due by {phase:?}"
                ));
            }
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(Failure::new(format!("simulation: {}", missing.join("; "))))
}

/// The phase of the workspace: the major and minor numbers of its version.
fn phase(manifest: &str) -> Result<(u64, u64), Failure> {
    let version = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .ok_or_else(|| Failure::new("Cargo.toml names no workspace version"))?;
    parse_phase(version).ok_or_else(|| Failure::new(format!("`{version}` is not a version")))
}

/// The major and minor numbers of `text`, such as `0.9` or `0.9.1`.
fn parse_phase(text: &str) -> Option<(u64, u64)> {
    let mut parts = text.trim().trim_matches('"').split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The invariants of `invariants.md`, by their rule identifier, whose phase is at most
/// `phase` (MG-REQ-0135).
pub(crate) fn due_invariants(invariants: &str, phase: (u64, u64)) -> Vec<String> {
    let mut due = Vec::new();
    let mut current: Option<String> = None;
    for line in invariants.lines() {
        if let Some(heading) = line.strip_prefix("### ") {
            current = heading
                .contains(" INV-")
                .then(|| heading.split_whitespace().next().map(str::to_owned))
                .flatten();
        } else if let (Some(id), Some(at)) = (&current, line.strip_prefix("- Phase: "))
            && parse_phase(at).is_some_and(|at| at <= phase)
        {
            due.push(id.clone());
        }
    }
    due
}

/// Runs `count` seeds from `first` of each group of scenarios, at commit `head`, and returns
/// what they printed.
fn run_seeds(
    root: &Path,
    head: &str,
    scenarios: &[Scenario],
    first: u64,
    count: u64,
    release: bool,
) -> Result<Report, Failure> {
    let last = first
        .checked_add(count)
        .ok_or_else(|| Failure::new("the seeds run past the largest number"))?;
    let envs = [
        (
            "MERGUS_SIMULATION_FIRST_SEED",
            OsString::from(first.to_string()),
        ),
        ("MERGUS_SIMULATION_SEEDS", OsString::from(count.to_string())),
        ("MERGUS_SIMULATION_COMMIT", OsString::from(head)),
    ];
    let mut report = Report::default();
    for &(package, target, tests) in scenarios {
        let args = test_args(package, target, tests, release);
        if !run_group(root, &args, &envs, &mut report)? {
            return Err(Failure::new(format!(
                "simulation: a seed of {first}..{last} broke an invariant at commit {head}; the \
                 failure above names it and the command that replays it"
            )));
        }
    }
    say(&format!(
        "simulation: seeds {first}..{last} passed at commit {head}"
    ));
    Ok(report)
}

/// Runs `cargo <args>` with `envs`, showing and reading every line it prints into `report`;
/// returns whether it succeeded.
fn run_group(
    root: &Path,
    args: &[String],
    envs: &[(&str, OsString)],
    report: &mut Report,
) -> Result<bool, Failure> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut child = Command::new(cargo)
        .args(args)
        .envs(envs.iter().map(|(name, value)| (name, value)))
        .current_dir(root)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| Failure::new(format!("cannot run cargo: {error}")))?;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            report.read(&line);
            say(&line);
        }
    }
    let status = child
        .wait()
        .map_err(|error| Failure::new(error.to_string()))?;
    Ok(status.success())
}

/// The arguments of `cargo` that run the scenarios `tests` one after the other, with their
/// output shown, on a release build when `release`.
pub(crate) fn test_args(package: &str, target: &str, tests: &[&str], release: bool) -> Vec<String> {
    let mut args = vec!["test".to_owned(), "--locked".to_owned()];
    if release {
        args.push("--release".to_owned());
    }
    args.extend(["--package", package, "--test", target, "--"].map(str::to_owned));
    args.extend(tests.iter().map(|test| (*test).to_owned()));
    args.extend(["--exact", "--nocapture", "--test-threads", "1"].map(str::to_owned));
    args
}

/// The commit under test: `MERGUS_SIMULATION_HEAD`, the head of a pull request, when CI sets
/// it, else the commit checked out in `root`.
fn head(root: &Path) -> Result<String, Failure> {
    if let Some(head) = std::env::var("MERGUS_SIMULATION_HEAD")
        .ok()
        .filter(|head| !head.is_empty())
    {
        return Ok(head);
    }
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .map_err(|error| Failure::new(format!("cannot run git: {error}")))?;
    if !output.status.success() {
        return Err(Failure::new("`git rev-parse HEAD` failed"));
    }
    String::from_utf8(output.stdout)
        .map(|text| text.trim().to_owned())
        .map_err(|_| Failure::new("`git rev-parse HEAD` printed non-UTF-8"))
}

/// Prints one line of the report on standard output.
#[expect(
    clippy::print_stdout,
    reason = "MG-REQ-0198: `cargo xtask simulation` reports the seeds it ran and the commit"
)]
fn say(line: &str) {
    println!("{line}");
}

#[cfg(test)]
mod tests {
    use super::{Report, Seeds, due_invariants, first_seed, parse, parse_phase, test_args};

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn mg_req_0198_seeds_of_a_pull_request() {
        let range = |first, count| Seeds::Range { first, count };
        assert_eq!(parse(&args("--seeds 1000")).unwrap(), range(None, 1_000));
        assert_eq!(
            parse(&args("--seeds 5 --first 7")).unwrap(),
            range(Some(7), 5)
        );
    }

    #[test]
    fn mg_req_0129_seeds_start_at_the_head_commit() {
        assert_eq!(first_seed("0000002a9f").unwrap(), 42);
        assert_eq!(first_seed("ffffffff").unwrap(), 4_294_967_295);
        assert!(first_seed("abc").is_err());
        assert!(first_seed("zzzzzzzz00").is_err());
    }

    #[test]
    fn mg_req_0198_replay_and_campaign() {
        let replay = parse(&args("--seed 42 --commit abc123")).unwrap();
        let commit = Some("abc123".to_owned());
        assert_eq!(replay, Seeds::Replay { seed: 42, commit });
        let campaign = parse(&args("--first 99 --minutes 330")).unwrap();
        assert_eq!(
            campaign,
            Seeds::Campaign {
                first: 99,
                minutes: 330
            }
        );
        // MG-REQ-0129.2: the campaign runs a release build; every run shows its lines.
        let run = test_args("p", "t", &["a", "b"], true);
        assert!(run.contains(&"--release".to_owned()));
        assert!(run.ends_with(
            &["a", "b", "--exact", "--nocapture", "--test-threads", "1"].map(str::to_owned)
        ));
        assert!(!test_args("p", "t", &["a"], false).contains(&"--release".to_owned()));
    }

    #[test]
    fn mg_req_0198_wrong_arguments_are_refused() {
        for wrong in [
            "",
            "--seeds",
            "--seeds x",
            "--seeds 0",
            "--seeds 1 --seed 2",
            "--seed 1 --minutes 3",
            "--minutes 3",
            "--seeds 1 --seeds 2",
            "--other 1",
        ] {
            assert!(parse(&args(wrong)).is_err(), "accepted `{wrong}`");
        }
    }

    #[test]
    fn mg_req_0129_reads_the_lines_of_the_scenarios() {
        let mut report = Report::default();
        for line in [
            "simulation-reached pointer file-system.rename crash",
            "simulation-reached pointer none ducklake-catalog-error",
            "simulation-reached pointer none ducklake-catalog-error",
            "simulation-points pointer 6 5",
            "simulation-invariant pointer MG-REQ-0140",
            "simulation-time pointer 1500",
            "test scenarios::pointer ... ok",
            "test scenarios::readers ... simulation-reached readers none clock-jump",
        ] {
            report.read(line);
        }
        assert_eq!(report.triples.len(), 3);
        assert_eq!(report.points["pointer"], (6, 5));
        assert!(report.invariants.contains("MG-REQ-0140"));
        assert_eq!(report.simulated, 1_500);
    }

    #[test]
    fn mg_req_0135_invariants_due_by_the_phase() {
        let invariants = "### MG-REQ-0140 · INV-01 A\n\n- Phase: 0.5\n\n\
                          ### MG-REQ-0141 · INV-02 B\n- Phase: 0.11\n\n\
                          ### MG-REQ-0150 · New promises\n- Phase: 0.1\n";
        assert_eq!(due_invariants(invariants, (0, 9)), ["MG-REQ-0140"]);
        assert_eq!(
            due_invariants(invariants, (0, 11)),
            ["MG-REQ-0140", "MG-REQ-0141"]
        );
        assert_eq!(parse_phase("0.9.1"), Some((0, 9)));
    }
}
