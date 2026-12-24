// size: the builds of the two sides, their figures and the comparison, and their tests, in one command
//! `cargo xtask benchmarks --base <revision>`: the `divan` benchmarks of the targets of
//! `cli/performance.md`, compared with the base in the same run (MG-REQ-0109, MG-REQ-0181).
//!
//! Both are built once, then measured in turns, so that a runner that slows down slows both.
//! The figure of a benchmark is the least median of its turns: other programs only add time.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::failure::Failure;
use crate::json::Json;
use crate::revision;
use crate::revision::Program;

/// The benchmark of each target of MG-REQ-1341 whose command exists.
const TARGETS: [&str; 2] = ["help", "validate_200_models"];

/// How much slower than the base a benchmark may be, in percent.
const BUDGET: f64 = 10.0;

/// The turns of a first comparison.
const TURNS: usize = 3;

/// The turns added, once, when a benchmark is over its budget: a regression stays, noise goes.
const MORE_TURNS: usize = 6;

/// The benchmark target of `mergus-cli`, and the binary it starts.
const PROGRAMS: [&str; 2] = ["performance", "mergus"];

/// The nanoseconds of each benchmark, by name.
type Figures = BTreeMap<String, f64>;

/// The programs of the base or of the working tree.
struct Side {
    /// The benchmarks.
    benchmarks: PathBuf,
    /// The binary they start.
    binary: PathBuf,
    /// Where the benchmarks look for it, which is the same place for both sides.
    place: PathBuf,
}

/// Runs the benchmarks here and at the base, compares them and returns the figures.
///
/// # Errors
///
/// Fails if a benchmark is missing, cannot run or is over its budget.
pub(crate) fn run(root: &Path, args: &[String], program: Program<'_>) -> Result<String, Failure> {
    let base = match args {
        [flag, base] if flag == "--base" => base,
        _ => {
            return Err(Failure::new(
                "usage: cargo xtask benchmarks --base <revision>",
            ));
        }
    };
    if !has_benchmark(root, program)? {
        return Err(Failure::new(
            "check `benchmarks` failed: the workspace has no benchmark to run",
        ));
    }
    let kept = root.join("target").join("benchmarks");
    revision::empty_dir(&kept)?;
    let base_dir = root.join("target").join("benchmarks-base");
    revision::export(root, base, &base_dir)?;
    let base = if has_benchmark(&base_dir, program)? {
        Some(build(root, &base_dir, &kept.join("base"), program)?)
    } else {
        None
    };
    let change = build(root, root, &kept.join("change"), program)?;
    let mut before = Figures::new();
    let mut here = Figures::new();
    for turn in 0..TURNS + MORE_TURNS {
        if turn == TURNS && problems(&here, &before).is_empty() {
            break;
        }
        if let Some(base) = &base {
            keep_least(&mut before, measure(base, program)?);
        }
        keep_least(&mut here, measure(&change, program)?);
    }
    let shown = shown(&here, &before);
    let mut problems = problems(&here, &before);
    if !problems.is_empty() {
        problems.push(shown.clone());
    }
    Failure::from_problems("benchmarks", &problems)?;
    Ok(shown)
}

/// Whether the workspace in `dir` has a benchmark target.
fn has_benchmark(dir: &Path, program: Program<'_>) -> Result<bool, Failure> {
    let mut command = Command::new("cargo");
    command
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .current_dir(dir);
    let metadata = Json::parse(&output(&mut command, program)?)?;
    let packages = metadata.get("packages").map(Json::items);
    Ok(packages
        .unwrap_or_default()
        .iter()
        .flat_map(|package| package.get("targets").map(Json::items).unwrap_or_default())
        .flat_map(|target| target.get("kind").map(Json::items).unwrap_or_default())
        .any(|kind| kind.as_str() == Some("bench")))
}

/// Builds the benchmarks of the workspace in `dir` and keeps their programs in `kept`.
///
/// Both workspaces build in the target directory of `root`, so they share their dependencies.
/// Their own crates look the same to `cargo`, which would take those of the other side for
/// fresh: they are removed first.
fn build(root: &Path, dir: &Path, kept: &Path, program: Program<'_>) -> Result<Side, Failure> {
    let cargo = |args: &[&str]| {
        let mut command = Command::new("cargo");
        command
            .args(args)
            .env("CARGO_TARGET_DIR", root.join("target"))
            .current_dir(dir);
        output(&mut command, program)
    };
    cargo(&["clean", "--locked", "--release", "--workspace"])?;
    let built = cargo(&[
        "bench",
        "--locked",
        "--package",
        "mergus-cli",
        "--bench",
        PROGRAMS[0],
        "--no-run",
        "--message-format=json-render-diagnostics",
    ])?;
    revision::empty_dir(kept)?;
    let [benchmarks, place] = PROGRAMS.map(|name| executable(&built, name));
    let (benchmarks, place) = (benchmarks?, place?);
    let [kept_benchmarks, binary] = PROGRAMS.map(|name| kept.join(name));
    copy(&benchmarks, &kept_benchmarks)?;
    copy(&place, &binary)?;
    Ok(Side {
        benchmarks: kept_benchmarks,
        binary,
        place,
    })
}

/// The path of the program `name` among the messages `cargo` printed, one JSON value per line.
fn executable(messages: &str, name: &str) -> Result<PathBuf, Failure> {
    for line in messages.lines() {
        let message = Json::parse(line)?;
        let target = message.get("target").and_then(|target| target.get("name"));
        let path = message.get("executable").and_then(Json::as_str);
        if let Some(path) = path.filter(|_| target.and_then(Json::as_str) == Some(name)) {
            return Ok(PathBuf::from(path));
        }
    }
    Err(Failure::new(format!("`cargo bench` built no `{name}`")))
}

/// Copies a program over what `to` holds. That goes first: `cargo` links it to a file of its
/// own, which must not change.
fn copy(from: &Path, to: &Path) -> Result<(), Failure> {
    if to.exists() {
        fs::remove_file(to).map_err(|error| Failure::io(to, &error))?;
    }
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| Failure::io(from, &error))
}

/// Runs the benchmarks of one side once, with its own binary in place.
fn measure(side: &Side, program: Program<'_>) -> Result<Figures, Failure> {
    copy(&side.binary, &side.place)?;
    output(Command::new(&side.benchmarks).arg("--bench"), program).map(|text| medians(&text))
}

/// Runs a command that must succeed and returns its standard output.
fn output(command: &mut Command, program: Program<'_>) -> Result<String, Failure> {
    let ran = program(command)?;
    if ran.code == Some(0) {
        return Ok(ran.stdout);
    }
    let args: Vec<_> = command
        .get_args()
        .map(|arg| arg.to_string_lossy())
        .collect();
    Err(Failure::new(format!(
        "`{} {}` failed: {:?}",
        command.get_program().to_string_lossy(),
        args.join(" "),
        ran.code
    )))
}

/// Reads the median of each benchmark from the table `divan` prints: a branch and the name,
/// then the columns `fastest`, `slowest`, `median`, `mean`, `samples` and `iters`.
fn medians(text: &str) -> Figures {
    text.lines()
        .filter_map(|line| {
            let row = line.trim_start_matches(['│', '├', '╰', '─', ' ']);
            let mut columns = row.split('│');
            let name = columns.next()?.split_whitespace().next()?;
            let median = nanoseconds(columns.nth(1)?)?;
            Some((name.to_owned(), median))
        })
        .collect()
}

/// Reads a time as `divan` writes it, such as `12.3 ms`.
fn nanoseconds(text: &str) -> Option<f64> {
    let (number, unit) = text.trim().split_once(' ')?;
    let scale = match unit {
        "ns" => 1.0,
        "µs" => 1e3,
        "ms" => 1e6,
        "s" => 1e9,
        _ => return None,
    };
    Some(number.parse::<f64>().ok()? * scale)
}

/// Keeps in `best` the least figure of each benchmark.
fn keep_least(best: &mut Figures, turn: Figures) {
    for (name, figure) in turn {
        best.entry(name)
            .and_modify(|least| *least = least.min(figure))
            .or_insert(figure);
    }
}

/// How much slower `here` is than `before`, in percent; negative when it is faster.
fn slowdown(here: f64, before: f64) -> f64 {
    (here / before - 1.0) * 100.0
}

/// The targets without a benchmark, and the benchmarks over their budget.
fn problems(here: &Figures, before: &Figures) -> Vec<String> {
    let missing = TARGETS
        .iter()
        .filter(|name| !here.contains_key(**name))
        .map(|name| format!("the target `{name}` has no benchmark"));
    let gone = before
        .keys()
        .filter(|name| !here.contains_key(*name) && !TARGETS.contains(&name.as_str()))
        .map(|name| format!("the benchmark `{name}` of the base is gone"));
    let slower = here.iter().filter_map(|(name, here)| {
        let before = before.get(name)?;
        (*here > before * (1.0 + BUDGET / 100.0)).then(|| {
            let percent = slowdown(*here, *before);
            format!("`{name}` is {percent:.1} % slower than its base, more than {BUDGET} %")
        })
    });
    missing.chain(gone).chain(slower).collect()
}

/// The figures of both, one line per benchmark.
fn shown(here: &Figures, before: &Figures) -> String {
    let lines: Vec<String> = here
        .iter()
        .map(|(name, figure)| {
            let milliseconds = figure / 1e6;
            match before.get(name) {
                Some(before) => format!(
                    "benchmarks: {name} {milliseconds:.2} ms, {:+.1} % from its base",
                    slowdown(*figure, *before)
                ),
                None => format!("benchmarks: {name} {milliseconds:.2} ms, no baseline yet"),
            }
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::process::Command;

    use super::{
        Figures, MORE_TURNS, Path, TARGETS, TURNS, executable, keep_least, medians, nanoseconds,
        problems, run,
    };
    use crate::failure::Failure;
    use crate::revision::Ran;
    use crate::revision::tests::repository;

    /// What `divan` 0.1.21 prints, with the wide columns cut.
    const TABLE: &str = "\
Timer precision: 20 ns
performance             fastest       │ slowest       │ median        │ mean          │ samples │ iters
├─ help                 4.812 ms      │ 9.21 ms       │ 5.03 ms       │ 5.1 ms        │ 100     │ 100
╰─ validate_200_models  210.4 ms      │ 1.2 s         │ 221.9 ms      │ 230 ms        │ 40      │ 40
";

    fn figures(help: f64, validate: f64) -> Figures {
        [
            ("help".to_owned(), help),
            ("validate_200_models".to_owned(), validate),
        ]
        .into()
    }

    /// Runs the check with a `cargo` whose benchmarks take `here` milliseconds in the working
    /// tree and `before` at the base, `None` for a base without benchmarks. It also returns how
    /// many times the benchmarks ran.
    fn on_change(before: Option<u32>, here: Option<u32>) -> (Result<String, Failure>, usize) {
        let root = repository("benchmarks", &[("Cargo.toml", "")]);
        let runs = Cell::new(0);
        let place = root.join("mergus");
        let program = |command: &mut Command| {
            let at_root = command.get_current_dir() == Some(root.as_path());
            let time = if at_root { here } else { before };
            let stdout = match command.get_args().next().and_then(|first| first.to_str()) {
                Some("metadata") => {
                    let kind = if time.is_some() { "bench" } else { "bin" };
                    format!(r#"{{"packages": [{{"targets": [{{"kind": ["{kind}"]}}]}}]}}"#)
                }
                Some("clean") => String::new(),
                Some("bench") => {
                    // The binary of each side holds its time.
                    fs::write(&place, time.unwrap().to_string()).unwrap();
                    let place = place.to_str().unwrap().replace('\\', "/");
                    let artifact = |name| {
                        format!(r#"{{"target": {{"name": "{name}"}}, "executable": "{place}"}}"#)
                    };
                    let library = r#"{"target": {"name": "mergus"}, "executable": null}"#;
                    [library, &artifact("mergus"), &artifact("performance")].join("\n")
                }
                _ => {
                    runs.set(runs.get() + 1);
                    let time = fs::read_to_string(&place).unwrap();
                    format!(
                        "├─ help  1 ms │ 1 ms │ {time} ms │ 1 ms │ 9 │ 9\n\
                         ╰─ validate_200_models 1 ms │ 1 ms │ 1 ms │ 1 ms │ 9 │ 9\n"
                    )
                }
            };
            Ok(Ran {
                code: Some(0),
                stdout,
            })
        };
        let args = ["--base".to_owned(), "HEAD".to_owned()];
        (run(&root, &args, &program), runs.get())
    }

    #[test]
    fn mg_req_0109_the_base_and_the_change_run_in_turns() {
        let (found, runs) = on_change(Some(100), Some(105));
        assert_eq!(
            found.unwrap(),
            "benchmarks: help 105.00 ms, +5.0 % from its base\n\
             benchmarks: validate_200_models 1.00 ms, +0.0 % from its base"
        );
        assert_eq!(runs, 2 * TURNS);
        let (found, runs) = on_change(Some(100), Some(120));
        assert!(format!("{:?}", found.unwrap_err()).contains("`help` is 20.0 % slower"));
        assert_eq!(runs, 2 * (TURNS + MORE_TURNS));
    }

    #[test]
    fn mg_req_0109_no_benchmark_to_run_fails() {
        let (found, runs) = on_change(None, Some(100));
        assert!(found.unwrap().contains("help 100.00 ms, no baseline yet"));
        assert_eq!(runs, TURNS);
        let (found, runs) = on_change(Some(100), None);
        assert!(format!("{:?}", found.unwrap_err()).contains("no benchmark to run"));
        assert_eq!(runs, 0);
    }

    #[test]
    fn mg_req_0109_a_benchmark_that_fails_is_not_a_figure() {
        let fails = |_: &mut Command| {
            Ok(Ran {
                code: Some(101),
                stdout: String::new(),
            })
        };
        let args = ["--base".to_owned(), "HEAD".to_owned()];
        let failure = run("".as_ref(), &args, &fails).unwrap_err();
        assert!(format!("{failure:?}").contains("`cargo metadata"));
        let other = ["--other".to_owned(), "HEAD".to_owned()];
        for args in [&args[1..], &other] {
            let failure = run("".as_ref(), args, &fails).unwrap_err();
            assert!(format!("{failure:?}").starts_with("usage: cargo xtask benchmarks"));
        }
    }

    #[test]
    fn mg_req_0109_a_build_without_the_benchmarks_fails() {
        let built = r#"{"target": {"name": "mergus"}, "executable": "a/mergus"}"#;
        assert_eq!(executable(built, "mergus").unwrap(), Path::new("a/mergus"));
        let failure = executable(built, "performance").unwrap_err();
        assert!(format!("{failure:?}").contains("built no `performance`"));
    }

    #[test]
    fn mg_req_0109_medians_are_read_from_the_table() {
        assert_eq!(medians(TABLE), figures(5.03e6, 221.9e6));
        assert_eq!(nanoseconds(" 1.5 µs "), Some(1_500.0));
        assert_eq!(nanoseconds("2 ns"), Some(2.0));
        assert_eq!(nanoseconds("2 s"), Some(2e9));
        assert_eq!(nanoseconds("median"), None);
    }

    #[test]
    fn mg_req_0109_a_benchmark_over_its_budget_fails() {
        let before = figures(100.0, 100.0);
        assert!(problems(&figures(109.9, 110.0), &before).is_empty());
        let limit = 100.0 * (1.0 + 10.0 / 100.0);
        assert!(problems(&figures(limit, limit), &before).is_empty());
        let found = problems(&figures(100.0, 111.0), &before);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("`validate_200_models` is 11.0 % slower"));
    }

    #[test]
    fn mg_req_0109_every_target_has_a_benchmark() {
        let found = problems(&Figures::new(), &Figures::new());
        assert_eq!(found.len(), TARGETS.len());
        assert!(problems(&figures(1.0, 1.0), &Figures::new()).is_empty());
    }

    #[test]
    fn mg_req_0109_a_benchmark_may_not_disappear() {
        let mut before = figures(1.0, 1.0);
        before.insert("run".to_owned(), 1.0);
        let found = problems(&figures(1.0, 1.0), &before);
        assert_eq!(found, ["the benchmark `run` of the base is gone"]);
    }

    #[test]
    fn mg_req_0109_the_least_of_the_turns_counts() {
        let mut best = figures(5.0, 5.0);
        keep_least(&mut best, figures(4.0, 9.0));
        assert_eq!(best, figures(4.0, 5.0));
    }
}
