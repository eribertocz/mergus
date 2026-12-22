//! `cargo xtask benchmarks --base <revision>`: the `divan` benchmarks of the targets of
//! `cli/performance.md`, compared with the base in the same run (MG-REQ-0109, MG-REQ-0181).
//!
//! The base and the working tree are measured in turns, so that a runner that slows down slows
//! both. The figure of a benchmark is the least median of its turns: other programs only add
//! time.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use crate::failure::Failure;
use crate::json::Json;
use crate::revision;
use crate::revision::Program;

/// The benchmark of each target of MG-REQ-1341 whose command exists.
const TARGETS: [&str; 1] = ["validate_200_models"];

/// How much slower than the base a benchmark may be, in percent.
const BUDGET: f64 = 10.0;

/// The turns of a first comparison.
const TURNS: usize = 3;

/// The turns added, once, when a benchmark is over its budget: a regression stays, noise goes.
const MORE_TURNS: usize = 6;

/// The nanoseconds of each benchmark, by name.
type Figures = BTreeMap<String, f64>;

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
    let base_dir = root.join("target").join("benchmarks-base");
    revision::export(root, base, &base_dir)?;
    let compared = has_benchmark(&base_dir, program)?;
    let mut before = Figures::new();
    let mut here = Figures::new();
    for turn in 0..TURNS + MORE_TURNS {
        if turn == TURNS && problems(&here, &before).is_empty() {
            break;
        }
        if compared {
            keep_least(&mut before, measure(root, &base_dir, program)?);
        }
        keep_least(&mut here, measure(root, root, program)?);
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

/// Runs the benchmarks of the workspace in `dir` once. Both workspaces build in the target
/// directory of `root`, so they share their dependencies.
fn measure(root: &Path, dir: &Path, program: Program<'_>) -> Result<Figures, Failure> {
    let mut command = Command::new("cargo");
    command
        .args(["bench", "--locked", "--package", "mergus-cli"])
        .args(["--bench", "performance"])
        .env("CARGO_TARGET_DIR", root.join("target"))
        .current_dir(dir);
    output(&mut command, program).map(|text| medians(&text))
}

/// Runs a `cargo` command that must succeed and returns its standard output.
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
        "`cargo {}` failed: {:?}",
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
    use std::process::Command;

    use super::{
        Figures, MORE_TURNS, TARGETS, TURNS, keep_least, medians, nanoseconds, problems, run,
    };
    use crate::failure::Failure;
    use crate::revision::Ran;
    use crate::revision::tests::repository;

    /// What `divan` 0.1.21 prints, with the wide columns cut.
    const TABLE: &str = "\
Timer precision: 20 ns
performance             fastest       │ slowest       │ median        │ mean          │ samples │ iters
├─ plan                 4.812 ms      │ 9.21 ms       │ 5.03 ms       │ 5.1 ms        │ 100     │ 100
╰─ validate_200_models  210.4 ms      │ 1.2 s         │ 221.9 ms      │ 230 ms        │ 40      │ 40
";

    fn figures(plan: f64, validate: f64) -> Figures {
        [
            ("plan".to_owned(), plan),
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
        let program = |command: &mut Command| {
            let at_root = command.get_current_dir() == Some(root.as_path());
            let time = if at_root { here } else { before };
            let metadata = command.get_args().next() == Some("metadata".as_ref());
            let stdout = match time {
                _ if !metadata => {
                    runs.set(runs.get() + 1);
                    let time = time.unwrap();
                    format!(
                        "├─ plan  1 ms │ 1 ms │ {time} ms │ 1 ms │ 9 │ 9\n\
                         ╰─ validate_200_models 1 ms │ 1 ms │ 1 ms │ 1 ms │ 9 │ 9\n"
                    )
                }
                Some(_) => r#"{"packages": [{"targets": [{"kind": ["bench"]}]}]}"#.to_owned(),
                None => r#"{"packages": [{"targets": [{"kind": ["bin"]}]}]}"#.to_owned(),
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
            "benchmarks: plan 105.00 ms, +5.0 % from its base\n\
             benchmarks: validate_200_models 1.00 ms, +0.0 % from its base"
        );
        assert_eq!(runs, 2 * TURNS);
        let (found, runs) = on_change(Some(100), Some(120));
        assert!(format!("{:?}", found.unwrap_err()).contains("`plan` is 20.0 % slower"));
        assert_eq!(runs, 2 * (TURNS + MORE_TURNS));
    }

    #[test]
    fn mg_req_0109_no_benchmark_to_run_fails() {
        let (found, runs) = on_change(None, Some(100));
        assert!(found.unwrap().contains("plan 100.00 ms, no baseline yet"));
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
        let failure = run("".as_ref(), &args[1..], &fails).unwrap_err();
        assert!(format!("{failure:?}").starts_with("usage: cargo xtask benchmarks"));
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
