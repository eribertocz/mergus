// size: the two uses of the results of `cargo mutants`, the change and the score, and their tests, in one command
//! `cargo xtask mutation`: what `cargo-mutants` finds that no test catches (MG-REQ-0159).
//!
//! - `--base <revision> --explained <file> --shard <k>/<n>` runs the mutants of the changes
//!   since the base and fails when a mutant is left uncaught, unless the text of the file, the
//!   body of the pull request, explains it. The last two arguments may be left out.
//! - `--score <directory> --shards <count>` reads the results of the shards of the full set
//!   and fails when the score of the scored crates is under the floor.

mod diff;

use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::boundaries::crates::{Layer, find};
use crate::failure::Failure;
use crate::json::Json;
use crate::revision::Program;
use crate::{revision, workspace};

/// The least score, in percent of the viable mutants.
const FLOOR: usize = 80;

/// The highest layer whose crates are scored whole.
const SCORED_LAYER: u8 = 2;

/// The code of the higher layers that publishes.
const PUBLICATION: [&str; 2] = ["crates/mergus-catalog/", "crates/mergus-publish/"];

/// The conditions of code that Linux, where the mutants run, does not compile.
const NOT_ON_LINUX: [&str; 6] = [
    "#[cfg(windows)]",
    "#[cfg(not(unix))]",
    "#[cfg(target_os = \"macos\")]",
    "#[cfg(target_os = \"windows\")]",
    "#[cfg(not(target_os = \"linux\"))]",
    "#[cfg(not(any(target_os = \"linux\", target_os = \"macos\", windows)))]",
];

/// The file in which `cargo mutants` leaves what became of each mutant.
const OUTCOMES: &str = "outcomes.json";

/// How the tests judge a mutant: the first one that fails ends it, and a crate without tests
/// catches none, as with `cargo test`.
const TESTS: [&str; 7] = [
    "--test-tool",
    "nextest",
    "--",
    "--profile",
    "mutants",
    "--fail-fast",
    "--no-tests=pass",
];

/// The fewest words that explain why a mutant is equivalent.
const EXPLANATION_WORDS: usize = 3;

const USAGE: &str = "usage: cargo xtask mutation --base <revision> [--explained <file>] \
                     [--shard <k>/<n>], or cargo xtask mutation --score <directory> --shards \
                     <count>";

/// Runs the mutants of a change, or scores the results of the full set, and returns what it
/// found.
///
/// # Errors
///
/// Fails if the arguments are wrong, `cargo mutants` cannot run, or the check does not pass.
pub(crate) fn run(root: &Path, args: &[String], program: Program<'_>) -> Result<String, Failure> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--score", directory, "--shards", count] => {
            let count = count.parse().map_err(|_| Failure::new(USAGE))?;
            score(root, Path::new(directory), count)
        }
        ["--base", base, ref options @ ..] => {
            let (explained, shard) = match *options {
                [] => (None, None),
                ["--explained", file] => (Some(file), None),
                ["--shard", shard] => (None, Some(shard)),
                ["--explained", file, "--shard", shard] => (Some(file), Some(shard)),
                _ => return Err(Failure::new(USAGE)),
            };
            let body = explained
                .map(|file| workspace::read(Path::new(file)))
                .transpose()?
                .unwrap_or_default();
            changed(root, base, shard, &body, program)
        }
        _ => Err(Failure::new(USAGE)),
    }
}

/// Runs the mutants of the changes since `base`, those of `shard` when it is given; `body` is
/// that of the pull request.
fn changed(
    root: &Path,
    base: &str,
    shard: Option<&str>,
    body: &str,
    program: Program<'_>,
) -> Result<String, Failure> {
    let output = root.join("target").join("mutation");
    revision::empty_dir(&output)?;
    let diff = output.join("changes.diff");
    let changes = diff::readable(&revision::diff(root, base)?);
    fs::write(&diff, changes).map_err(|error| Failure::io(&diff, &error))?;
    let mut command = Command::new("cargo");
    command
        .args(["mutants", "--workspace", "--in-place", "--in-diff"])
        .arg(&diff)
        .arg("--output")
        .arg(&output)
        .current_dir(root)
        .stdout(Stdio::inherit());
    if let Some(shard) = shard {
        command.args(["--shard", shard, "--sharding", "round-robin"]);
    }
    command.args(TESTS);
    let code = program(&mut command)?.code;
    // 2: some mutants were not caught. 3: some tests timed out on a mutant.
    if !matches!(code, Some(0 | 2 | 3)) {
        return Err(Failure::new(format!("`cargo mutants` failed: {code:?}")));
    }
    let outcomes = output.join("mutants.out").join(OUTCOMES);
    // A change without mutants leaves no outcome.
    let tally = if outcomes.is_file() {
        Tally::read(root, &[outcomes], |_| true)?
    } else {
        Tally::default()
    };
    Failure::from_problems("mutation", &unexplained(&tally.missed, body))?;
    Ok(format!(
        "mutation: {} mutants of the change caught, {} explained",
        tally.caught,
        tally.missed.len()
    ))
}

/// The mutants of `missed` that `body` does not explain: a line of the body holds the mutant
/// and says why it is equivalent.
fn unexplained(missed: &[String], body: &str) -> Vec<String> {
    missed
        .iter()
        .filter(|mutant| {
            !body.lines().any(|line| {
                line.split_once(mutant.as_str())
                    .is_some_and(|(before, after)| {
                        words(before) + words(after) >= EXPLANATION_WORDS
                    })
            })
        })
        .map(|mutant| {
            format!(
                "no test catches `{mutant}`: test it, or say in the pull request, on one line \
                 with this text, why the mutant is equivalent"
            )
        })
        .collect()
}

/// How many words `text` has.
fn words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphabetic))
        .count()
}

/// The viable mutants, by what the tests did with them.
#[derive(Debug, Default, PartialEq)]
struct Tally {
    caught: usize,
    missed: Vec<String>,
}

impl Tally {
    /// Reads the mutants that `counts` accepts and Linux compiles from the `outcomes.json` of
    /// `cargo mutants` in `files`.
    fn read(root: &Path, files: &[PathBuf], counts: fn(&str) -> bool) -> Result<Self, Failure> {
        let mut tally = Self::default();
        for file in files {
            let json = Json::parse(&workspace::read(file)?)?;
            let outcomes = json
                .get("outcomes")
                .ok_or_else(|| Failure::new(format!("{}: no outcomes", workspace::shown(file))))?;
            for outcome in outcomes.items() {
                let mutant = outcome
                    .get("scenario")
                    .and_then(|scenario| scenario.get("Mutant")?.get("name")?.as_str());
                // The first outcome is that of the code without a mutant.
                let Some(mutant) = mutant else { continue };
                if !counts(mutant) || !runs_on_linux(root, mutant) {
                    continue;
                }
                match outcome.get("summary").and_then(Json::as_str) {
                    // A test that never ends on a mutant shows it, as one that fails does.
                    Some("CaughtMutant" | "Timeout") => tally.caught += 1,
                    Some("MissedMutant") => tally.missed.push(mutant.to_owned()),
                    Some("Unviable") => {}
                    other => {
                        return Err(Failure::new(format!(
                            "`{mutant}` has the outcome {other:?}"
                        )));
                    }
                }
            }
        }
        Ok(tally)
    }
}

/// Whether the code of a mutant, written `<path>:<line>:<column>: <change>`, is scored: that of
/// the crates of layers 0 to 2 and [`PUBLICATION`].
fn is_scored(mutant: &str) -> bool {
    let low = mutant
        .strip_prefix("crates/")
        .and_then(|rest| find(rest.split('/').next()?))
        .is_some_and(|found| matches!(found.layer, Layer::Number(layer) if layer <= SCORED_LAYER));
    low || PUBLICATION.iter().any(|path| mutant.starts_with(path))
}

/// Whether Linux compiles the code of a mutant. A file that cannot be read counts as compiled,
/// so that no mutant is left out by mistake.
fn runs_on_linux(root: &Path, mutant: &str) -> bool {
    let mut parts = mutant.split(':');
    let (Some(path), Some(Ok(line))) = (parts.next(), parts.next().map(str::parse::<usize>)) else {
        return true;
    };
    let path = root.join(path);
    let Ok(source) = workspace::read(&path) else {
        return true;
    };
    let others = other_systems(&source);
    !others.iter().any(|lines| lines.contains(&line)) && !in_module_of_another_system(&path)
}

/// Whether the file `path`, or the file of a module it is in, is one that its `mod` line gives
/// to another system. A file whose `mod` line is not found counts as compiled.
fn in_module_of_another_system(path: &Path) -> bool {
    let mut path = path.to_path_buf();
    while let Some((parent, name)) = declaration(&path) {
        let Ok(source) = workspace::read(&parent) else {
            return false;
        };
        let others = other_systems(&source);
        let mut lines = source
            .lines()
            .enumerate()
            .filter(|(_, line)| declares(line, &name))
            .map(|(index, _)| others.iter().any(|lines| lines.contains(&(index + 1))))
            .peekable();
        if lines.peek().is_some() && lines.all(|other| other) {
            return true;
        }
        path = parent;
    }
    false
}

/// The file that holds the `mod` line of the module in the file `path`, and the name of the
/// module; `None` for the root of a crate.
fn declaration(path: &Path) -> Option<(PathBuf, String)> {
    let stem = |path: &Path| Some(path.file_stem()?.to_str()?.to_owned());
    let (mut name, mut folder) = (stem(path)?, path.parent()?);
    if name == "mod" {
        (name, folder) = (stem(folder)?, folder.parent()?);
    }
    let parent = ["lib.rs", "main.rs", "mod.rs"]
        .map(|file| folder.join(file))
        .into_iter()
        .chain([folder.with_extension("rs")])
        .find(|file| file != path && file.is_file())?;
    let root = matches!(name.as_str(), "lib" | "main");
    (!root).then_some((parent, name))
}

/// Whether `line` declares the module `name` in a file of its own.
fn declares(line: &str, name: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    matches!(words.as_slice(), [.., "mod", last] if last.strip_suffix(';') == Some(name))
}

/// The lines, from 1, of the items and statements of `source` under one of [`NOT_ON_LINUX`]:
/// from the attribute to the line that closes its braces and brackets and ends it.
fn other_systems(source: &str) -> Vec<RangeInclusive<usize>> {
    let lines: Vec<&str> = source.lines().collect();
    let mut found = Vec::new();
    for (start, line) in lines.iter().enumerate() {
        if !NOT_ON_LINUX.contains(&line.trim()) {
            continue;
        }
        let mut depth = 0;
        let end = lines.iter().skip(start + 1).position(|line| {
            depth += line.matches(['{', '(', '[']).count();
            depth = depth.saturating_sub(line.matches(['}', ')', ']']).count());
            depth == 0 && line.trim_end().ends_with([';', '}', ','])
        });
        let end = end.map_or(lines.len(), |after| start + 2 + after);
        found.push(start + 1..=end);
    }
    found
}

/// Scores the outcomes in `directory`, which has one directory per shard.
fn score(root: &Path, directory: &Path, shards: usize) -> Result<String, Failure> {
    let files: Vec<PathBuf> = workspace::sorted_entries(directory)?
        .into_iter()
        .map(|shard| shard.join(OUTCOMES))
        .filter(|file| file.is_file())
        .collect();
    if files.len() != shards {
        return Err(Failure::new(format!(
            "check `mutation` failed: {} of the {shards} shards left outcomes",
            files.len()
        )));
    }
    judge(&Tally::read(root, &files, is_scored)?)
}

/// Compares a score with the floor.
fn judge(tally: &Tally) -> Result<String, Failure> {
    let viable = tally.caught + tally.missed.len();
    if viable == 0 {
        return Err(Failure::new(
            "check `mutation` failed: the outcomes have no mutant of the scored code",
        ));
    }
    let text = format!(
        "{} of {viable} viable mutants caught, {} %",
        tally.caught,
        tally.caught * 100 / viable
    );
    if tally.caught * 100 >= FLOOR * viable {
        Ok(format!("mutation: {text}"))
    } else {
        Err(Failure::new(format!(
            "check `mutation` failed: {text}, under the floor of {FLOOR} %; the first missed: \
             {}",
            tally.missed.first().map_or("none", String::as_str)
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use super::{
        TESTS, Tally, USAGE, is_scored, judge, other_systems, run, runs_on_linux, unexplained,
    };
    use crate::failure::Failure;
    use crate::revision::Ran;
    use crate::support::repository;
    use crate::support::scratch;

    const MUTANT: &str = "crates/mergus-plan/src/order.rs:12:5: replace rank -> usize with 0";
    const WHY: &str = "the caller adds the same rank to every model";

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    /// An `outcomes.json` with the code without a mutant, then `outcomes`.
    fn outcomes(outcomes: &[(&str, &str)]) -> String {
        let mut text = r#"{"outcomes": [{"scenario": "Baseline", "summary": "Success"}"#.to_owned();
        for (mutant, summary) in outcomes {
            text += &format!(
                r#", {{"scenario": {{"Mutant": {{"name": "{mutant}"}}}}, "summary": "{summary}"}}"#
            );
        }
        text + "]}"
    }

    /// Runs the check on a repository whose `cargo mutants` ends with `code` and `left`.
    fn on_change(
        code: i32,
        left: Option<&str>,
        args: &[&str],
    ) -> (Result<String, Failure>, Vec<String>) {
        let root = repository("mutation-change", &[("a.rs", "fn a() {}\n")]);
        fs::write(root.join("a.rs"), "fn b() {}\n").unwrap();
        let ran = RefCell::new(Vec::new());
        let program = |command: &mut Command| {
            let args: Vec<String> = command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            let output = root.join("target").join("mutation");
            let diff = fs::read_to_string(output.join("changes.diff")).unwrap();
            assert!(diff.contains("+fn b() {}"), "{diff}");
            assert_eq!(command.get_current_dir(), Some(root.as_path()));
            if let Some(left) = left {
                fs::create_dir_all(output.join("mutants.out")).unwrap();
                fs::write(output.join("mutants.out").join("outcomes.json"), left).unwrap();
            }
            *ran.borrow_mut() = args;
            Ok(Ran {
                code: Some(code),
                stdout: String::new(),
            })
        };
        let mut all = vec!["--base", "HEAD"];
        all.extend(args);
        (run(&root, &strings(&all), &program), ran.take())
    }

    /// A mutant may ask for memory without end: its test must die, not the runner that its
    /// four test processes share, which has 16 GB.
    #[test]
    fn mg_req_0107_a_runner_holds_the_tests_of_a_mutant() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = fs::read_to_string(root.join(".config").join("nextest.toml")).unwrap();
        let config: toml::Table = toml::from_str(&text).unwrap();
        let rules = config["profile"]["mutants"]["scripts"].as_array().unwrap();
        let [rule] = rules.as_slice() else {
            panic!("one wrapper for every test: {rules:?}");
        };
        assert_eq!(rule["filter"].as_str(), Some("all()"));
        assert_eq!(
            rule["platform"].as_str(),
            Some("cfg(target_os = \"linux\")")
        );
        let name = rule["run-wrapper"].as_str().unwrap();
        let command: Vec<&str> = config["scripts"]["wrapper"][name]["command"]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| word.as_str().unwrap())
            .collect();
        let [program, limit] = command[..] else {
            panic!("a program and its limit: {command:?}");
        };
        assert_eq!(program, "prlimit");
        let limit: u64 = limit.strip_prefix("--data=").unwrap().parse().unwrap();
        assert!(limit * 4 <= 12 << 30, "{limit}");
    }

    #[test]
    fn mg_req_0159_the_mutants_of_a_change_must_be_caught() {
        let left = outcomes(&[
            (MUTANT, "CaughtMutant"),
            ("a.rs:1:1: x", "Timeout"),
            ("a.rs:1:2: x", "Unviable"),
        ]);
        let (found, args) = on_change(3, Some(&left), &["--shard", "1/4"]);
        assert_eq!(
            found.unwrap(),
            "mutation: 2 mutants of the change caught, 0 explained"
        );
        assert_eq!(args[0], "mutants");
        // Each shard takes its part of every crate, the slow ones too.
        let (args, tests) = args.split_at(args.len() - TESTS.len());
        let shard = strings(&["--shard", "1/4", "--sharding", "round-robin"]);
        assert!(args.ends_with(&shard), "{args:?}");
        assert_eq!(tests, TESTS);

        let missed = outcomes(&[(MUTANT, "MissedMutant")]);
        let (found, _) = on_change(2, Some(&missed), &[]);
        assert!(format!("{:?}", found.unwrap_err()).contains(MUTANT));
    }

    #[test]
    fn mg_req_0159_the_body_explains_a_missed_mutant() {
        let body = scratch("mutation-body").join("body.md");
        fs::write(&body, format!("- `{MUTANT}`: {WHY}\n")).unwrap();
        let body = body.display().to_string();
        let missed = outcomes(&[(MUTANT, "MissedMutant")]);
        for more in [&[][..], &["--shard", "0/4"][..]] {
            let mut args = vec!["--explained", body.as_str()];
            args.extend(more);
            let (found, _) = on_change(2, Some(&missed), &args);
            assert!(
                found
                    .unwrap()
                    .ends_with("0 mutants of the change caught, 1 explained")
            );
        }
    }

    #[test]
    fn mg_req_0159_a_run_that_fails_is_not_a_result() {
        assert!(on_change(0, None, &[]).0.is_ok());
        assert!(on_change(4, None, &[]).0.is_err());
        let unknown = outcomes(&[(MUTANT, "Success")]);
        assert!(on_change(0, Some(&unknown), &[]).0.is_err());
        assert!(on_change(0, Some("{}"), &[]).0.is_err());
        for args in [&[][..], &["--base"], &["--score", "x", "--shards", "many"]] {
            let never = |_: &mut Command| -> Result<Ran, Failure> { panic!("nothing runs") };
            let failure = run(Path::new(""), &strings(args), &never).unwrap_err();
            assert_eq!(format!("{failure:?}"), USAGE);
        }
        let failure = on_change(0, None, &["--other"]).0.unwrap_err();
        assert_eq!(format!("{failure:?}"), USAGE);
    }

    #[test]
    fn mg_req_0159_an_uncaught_mutant_needs_an_explanation() {
        let missed = [MUTANT.to_owned()];
        assert_eq!(unexplained(&missed, "").len(), 1);
        assert_eq!(unexplained(&missed, &format!("- `{MUTANT}`")).len(), 1);
        assert_eq!(
            unexplained(&missed, &format!("- `{MUTANT}`: is fine")).len(),
            1
        );
        for line in [
            format!("- `{MUTANT}`: is the same"),
            format!("Every caller of {MUTANT} agrees"),
        ] {
            assert!(unexplained(&missed, &line).is_empty(), "{line}");
        }
    }

    #[test]
    fn mg_req_0159_an_explanation_covers_one_mutant() {
        let other = MUTANT.replace("with 0", "with 1");
        let body = format!("- `{MUTANT}`: {WHY}");
        let found = unexplained(&[MUTANT.to_owned(), other.clone()], &body);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains(&other));
    }

    #[test]
    fn mg_req_0159_the_scored_code_is_that_of_the_rule() {
        for (path, scored) in [
            ("crates/mergus-contracts/src/read.rs", true),
            ("crates/mergus-ports/src/clock.rs", true),
            ("crates/mergus-project/src/lib.rs", true),
            ("crates/mergus-plan/src/lib.rs", true),
            ("crates/mergus-catalog/src/pointer.rs", true),
            ("crates/mergus-publish/src/stage6/record.rs", true),
            ("crates/mergus-publish/src/lease.rs", true),
            ("crates/mergus-cycle/src/run/cycle.rs", false),
            ("crates/mergus-ops/src/lib.rs", false),
            ("crates/mergus-sim/src/lib.rs", false),
            ("crates/mergus-cli/src/main.rs", false),
            ("xtask/src/main.rs", false),
        ] {
            assert_eq!(is_scored(&format!("{path}:1:1: x")), scored, "{path}");
        }
    }

    #[test]
    fn mg_req_0159_code_linux_does_not_compile_is_left_out() {
        let source = "\
fn all() {
    #[cfg(unix)]
    let name = on_unix();
    #[cfg(windows)]
    let name = on_windows();
    show(name)
}

#[cfg(not(unix))]
#[doc(
    hidden,
    alias = \"another\",
)]
fn other() -> String {
    if quiet() {
        format!(\"{}\", 1)
    } else {
        String::new()
    }
}

fn last() {}
#[cfg(windows)]
fn cut(";
        assert_eq!(other_systems(source), [4..=5, 9..=20, 23..=24]);
        assert!(other_systems("fn all() {}\n").is_empty());

        let root = scratch("mutation-systems");
        let path = root.join("crates").join("mergus-ports");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("a.rs"), source).unwrap();
        let file = root.join("outcomes.json");
        let mutants = [5, 6].map(|line| format!("crates/mergus-ports/a.rs:{line}:1: x"));
        let missed = mutants
            .each_ref()
            .map(|mutant| (mutant.as_str(), "MissedMutant"));
        fs::write(&file, outcomes(&missed)).unwrap();
        let tally = Tally::read(&root, &[file], |_| true).unwrap();
        assert_eq!(tally.missed, mutants[1..]);
    }

    /// The root of the crate of the modules of other systems.
    const LIB: &str = "\
#[cfg(target_os = \"linux\")]
mod linux;
#[cfg(windows)]
#[deny(
    unsafe_code,
    reason = \"MG-REQ-0170\"
)]
pub(crate) mod windows;
#[cfg(target_os = \"macos\")]
mod macos;
#[cfg(any(target_os = \"linux\", target_os = \"macos\"))]
mod unix;
#[cfg(not(any(target_os = \"linux\", target_os = \"macos\", windows)))]
mod unsupported;
#[cfg(feature = \"windows\")]
mod unknown;
#[cfg(windows)]
mod both;
#[cfg(unix)]
mod both;
mod plain;
";

    /// The files of that crate.
    const FILES: [(&str, &str); 15] = [
        ("lib.rs", LIB),
        ("linux.rs", ""),
        ("unix.rs", ""),
        ("unsupported.rs", ""),
        ("unknown.rs", ""),
        ("both.rs", ""),
        ("undeclared.rs", ""),
        ("windows.rs", "mod process;\nmod gone;\n"),
        ("windows/process.rs", ""),
        ("macos/mod.rs", "mod inner;\n"),
        ("macos/inner.rs", ""),
        (
            "plain.rs",
            "mod kept;\n#[cfg(windows)]\nmod under;\nmod beside;\n",
        ),
        ("plain/under/mod.rs", ""),
        ("plain/kept.rs", ""),
        ("plain/beside.rs", ""),
    ];

    /// The `cfg` of a `mod` line holds for the file of the module and those under it; one that
    /// is not known, or that is not found, leaves nothing out.
    #[test]
    fn mg_req_0159_the_modules_of_other_systems_are_left_out() {
        let root = scratch("mutation-modules");
        let source = root.join("crates/mergus-confinement/src");
        for (path, text) in FILES {
            let path = source.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let on_linux = |path: &str| {
            let mutant = format!("crates/mergus-confinement/src/{path}:1:1: x");
            runs_on_linux(&root, &mutant)
        };
        for other in [
            "windows.rs",
            "windows/process.rs",
            "macos/mod.rs",
            "macos/inner.rs",
            "unsupported.rs",
            "plain/under/mod.rs",
        ] {
            assert!(!on_linux(other), "{other}");
        }
        for kept in [
            "lib.rs",
            "linux.rs",
            "unix.rs",
            "unknown.rs",
            "both.rs",
            "plain.rs",
            "plain/kept.rs",
            "plain/beside.rs",
            "undeclared.rs",
            "windows/gone.rs",
        ] {
            assert!(on_linux(kept), "{kept}");
        }
    }

    #[test]
    fn mg_req_0159_the_floor_is_80_percent_of_viable_mutants() {
        let judge = |caught, missed| {
            judge(&Tally {
                caught,
                missed: vec![MUTANT.to_owned(); missed],
            })
        };
        assert_eq!(
            judge(80, 20).unwrap(),
            "mutation: 80 of 100 viable mutants caught, 80 %"
        );
        let failure = format!("{:?}", judge(799, 201).unwrap_err());
        assert!(failure.contains("799 of 1000 viable mutants caught, 79 %"));
        assert!(judge(0, 0).is_err());
    }

    #[test]
    fn mg_req_0159_every_shard_must_leave_its_outcomes() {
        let root = scratch("mutation-shards");
        let other = "xtask/src/main.rs:1:1: x";
        for (shard, left) in [
            (
                "mutants-0",
                [(MUTANT, "CaughtMutant"), (other, "MissedMutant")],
            ),
            (
                "mutants-1",
                [(MUTANT, "CaughtMutant"), (other, "CaughtMutant")],
            ),
        ] {
            fs::create_dir_all(root.join(shard)).unwrap();
            fs::write(root.join(shard).join("outcomes.json"), outcomes(&left)).unwrap();
        }
        let directory = root.display().to_string();
        let never = |_: &mut Command| -> Result<Ran, Failure> { panic!("nothing runs") };
        let score = |shards| {
            let args = ["--score", directory.as_str(), "--shards", shards];
            run(&root, &strings(&args), &never)
        };
        assert_eq!(
            score("2").unwrap(),
            "mutation: 2 of 2 viable mutants caught, 100 %"
        );
        assert!(format!("{:?}", score("3").unwrap_err()).contains("2 of the 3 shards"));
    }
}
