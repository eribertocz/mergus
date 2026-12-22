//! `cargo xtask coverage --base <revision>`: the line and branch coverage of the workspace,
//! compared with the figures of `coverage.toml` (MG-REQ-0199).
//!
//! The figures only go up: those measured are at least the ones of the base, and a pull
//! request that gains a point or more raises them in `coverage.toml`.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::failure::Failure;
use crate::json::Json;
use crate::revision::Program;
use crate::{revision, workspace};

/// The toolchain that measures: branch coverage is unstable in Rust. It is the one the nightly
/// workflow fuzzes with, so that one pin serves both.
const TOOLCHAIN: &str = "nightly-2026-12-21";

/// The file that stores the figures.
const FILE: &str = "coverage.toml";

/// The gain, in points, from which a pull request raises the stored figures.
const RATCHET: f64 = 1.0;

/// The coverage of the workspace, in percent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Figures {
    lines: f64,
    branches: f64,
}

impl Figures {
    /// The two figures, each with its key in `coverage.toml`.
    fn named(self) -> [(&'static str, f64); 2] {
        [("lines", self.lines), ("branches", self.branches)]
    }
}

/// Measures the coverage, compares it with the figures stored here and at the base, and returns
/// it.
///
/// # Errors
///
/// Fails if a test fails, a file cannot be read or the figures break the ratchet.
pub(crate) fn run(root: &Path, args: &[String], program: Program<'_>) -> Result<String, Failure> {
    let base = match args {
        [flag, base] if flag == "--base" => base,
        _ => {
            return Err(Failure::new(
                "usage: cargo xtask coverage --base <revision>",
            ));
        }
    };
    let stored = parse(&workspace::read(&root.join(FILE))?)?;
    let before = revision::file_at(root, base, FILE)?
        .map(|text| parse(&text))
        .transpose()?;
    let measured = measure(root, program)?;
    Failure::from_problems("coverage", &problems(measured, stored, before))?;
    let [lines, branches] = measured
        .named()
        .map(|(name, figure)| format!("{name} {figure:.2} %"));
    Ok(format!("coverage: {lines}, {branches}"))
}

/// Runs every test with coverage and returns the figures of the whole workspace.
fn measure(root: &Path, program: Program<'_>) -> Result<Figures, Failure> {
    let output = root.join("target").join("coverage.json");
    let mut command = Command::new("cargo");
    command
        .args(["llvm-cov", "nextest", "--workspace", "--locked", "--branch"])
        .args(["--json", "--summary-only", "--output-path"])
        .arg(&output)
        .env("RUSTUP_TOOLCHAIN", TOOLCHAIN)
        // Cargo set them to the pinned toolchain when it started `xtask`.
        .env_remove("CARGO")
        .env_remove("RUSTC")
        .env_remove("RUSTDOC")
        .current_dir(root)
        .stdout(Stdio::inherit());
    let code = program(&mut command)?.code;
    if code != Some(0) {
        return Err(Failure::new(format!("`cargo llvm-cov` failed: {code:?}")));
    }
    totals(&workspace::read(&output)?)
}

/// Reads the totals of the JSON that `cargo llvm-cov --json --summary-only` writes.
fn totals(text: &str) -> Result<Figures, Failure> {
    let json = Json::parse(text)?;
    let totals = json
        .get("data")
        .and_then(|data| data.items().first())
        .and_then(|data| data.get("totals"));
    let percent = |what: &str| {
        let figure = totals.and_then(|totals| totals.get(what));
        let number = |key: &str| figure.and_then(|figure| figure.get(key)?.as_u64());
        match (number("covered"), number("count")) {
            (Some(covered), Some(count)) if count > 0 => Ok(percentage(covered, count)),
            _ => Err(Failure::new(format!("`cargo llvm-cov` measured no {what}"))),
        }
    };
    Ok(Figures {
        lines: percent("lines")?,
        branches: percent("branches")?,
    })
}

/// `part` of `whole` in percent.
#[expect(
    clippy::cast_precision_loss,
    reason = "counts of lines and branches are far below 2^52"
)]
fn percentage(part: u64, whole: u64) -> f64 {
    part as f64 * 100.0 / whole as f64
}

/// Reads `coverage.toml`.
fn parse(text: &str) -> Result<Figures, Failure> {
    let table: toml::Table = text
        .parse()
        .map_err(|error| Failure::new(format!("{FILE}: {error}")))?;
    let figure = |key: &str| {
        table
            .get(key)
            .and_then(toml::Value::as_float)
            .filter(|figure| (0.0..=100.0).contains(figure))
            .ok_or_else(|| Failure::new(format!("{FILE}: `{key}` is not a percentage")))
    };
    Ok(Figures {
        lines: figure("lines")?,
        branches: figure("branches")?,
    })
}

/// What breaks the ratchet: `stored` are the figures of `coverage.toml` here, and `before`
/// those at the base, or `None` when it has no such file.
fn problems(measured: Figures, stored: Figures, before: Option<Figures>) -> Vec<String> {
    let mut problems = Vec::new();
    let floor = before.unwrap_or(stored);
    let rows = measured.named().into_iter().zip(stored.named());
    for (((name, measured), (_, stored)), (_, floor)) in rows.zip(floor.named()) {
        if stored < floor {
            problems.push(format!(
                "{FILE} lowers `{name}` from {floor} to {stored}: the figures only go up"
            ));
        }
        if measured < floor.max(stored) {
            problems.push(format!(
                "`{name}` is {measured:.2} %, below the stored {} %: test the code this change \
                 leaves uncovered",
                floor.max(stored)
            ));
        } else if measured >= stored + RATCHET {
            problems.push(format!(
                "`{name}` is {measured:.2} %, a point or more above the stored {stored} %: raise \
                 it in {FILE} to {:.1}",
                (measured * 10.0).floor() / 10.0
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::{FILE, Figures, TOOLCHAIN, parse, problems, run, totals};
    use crate::failure::Failure;
    use crate::revision::Ran;
    use crate::revision::tests::repository;
    use crate::workspace;

    fn figures(lines: f64, branches: f64) -> Figures {
        Figures { lines, branches }
    }

    const REPORT: &str = r#"{"data": [{"totals": {
        "lines": {"count": 200, "covered": 183, "percent": 91.5},
        "branches": {"count": 8, "covered": 6, "notcovered": 2, "percent": 75}
    }}], "type": "llvm.coverage.json.export"}"#;

    /// Runs the check on a repository whose base and working tree store `lines`, with a
    /// `cargo llvm-cov` that ends with `code`.
    fn on_change(before: f64, stored: f64, code: i32) -> Result<String, Failure> {
        let text = |lines: f64| format!("lines = {lines:.1}\nbranches = 75.0\n");
        let root = repository("coverage-change", &[(FILE, &text(before))]);
        fs::write(root.join(FILE), text(stored)).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        let program = |command: &mut Command| {
            let env: Vec<_> = command.get_envs().collect();
            assert!(env.contains(&("RUSTUP_TOOLCHAIN".as_ref(), Some(TOOLCHAIN.as_ref()))));
            assert_eq!(command.get_current_dir(), Some(root.as_path()));
            fs::write(root.join("target").join("coverage.json"), REPORT).unwrap();
            Ok(Ran {
                code: Some(code),
                stdout: String::new(),
            })
        };
        run(&root, &["--base".to_owned(), "HEAD".to_owned()], &program)
    }

    #[test]
    fn mg_req_0199_the_measure_is_compared_with_the_base() {
        assert_eq!(
            on_change(91.0, 91.0, 0).unwrap(),
            "coverage: lines 91.50 %, branches 75.00 %"
        );
        let failure = format!("{:?}", on_change(92.0, 91.0, 0).unwrap_err());
        assert!(
            failure.contains("lowers `lines` from 92 to 91"),
            "{failure}"
        );
        assert!(on_change(91.0, 91.0, 1).is_err());
        let never = |_: &mut Command| -> Result<Ran, Failure> { panic!("nothing runs") };
        for args in [vec![], vec!["--other".to_owned(), "HEAD".to_owned()]] {
            let failure = run("".as_ref(), &args, &never).unwrap_err();
            assert!(format!("{failure:?}").starts_with("usage: cargo xtask coverage"));
        }
    }

    #[test]
    fn mg_req_0199_totals_are_read_from_the_report() {
        assert_eq!(totals(REPORT).unwrap(), figures(91.5, 75.0));
        let without = REPORT.replace("\"count\": 8", "\"count\": 0");
        let failure = totals(&without).unwrap_err();
        assert_eq!(
            format!("{failure:?}"),
            "`cargo llvm-cov` measured no branches"
        );
    }

    #[test]
    fn mg_req_0199_coverage_may_not_fall() {
        let stored = figures(90.0, 70.0);
        assert!(problems(figures(90.0, 70.9), stored, Some(stored)).is_empty());
        let found = problems(figures(89.99, 70.0), stored, Some(stored));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("`lines` is 89.99 %, below the stored 90 %"));
    }

    #[test]
    fn mg_req_0199_a_gain_of_a_point_raises_the_figures() {
        let before = figures(90.0, 70.0);
        let found = problems(figures(90.5, 71.27), before, Some(before));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].ends_with("raise it in coverage.toml to 71.2"));
        assert_eq!(problems(figures(91.0, 70.0), before, Some(before)).len(), 1);
        let raised = figures(90.0, 71.2);
        assert!(problems(figures(90.5, 71.27), raised, Some(before)).is_empty());
    }

    #[test]
    fn mg_req_0199_the_stored_figures_only_go_up() {
        let lowered = figures(80.0, 70.0);
        let found = problems(figures(80.5, 70.0), lowered, Some(figures(90.0, 70.0)));
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].starts_with("coverage.toml lowers `lines` from 90 to 80"));
        assert!(found[1].contains("below the stored 90 %"));
    }

    #[test]
    fn mg_req_0199_the_first_figures_are_those_of_the_file() {
        let stored = figures(90.0, 70.0);
        assert!(problems(stored, stored, None).is_empty());
        assert_eq!(problems(figures(89.0, 70.0), stored, None).len(), 1);
    }

    #[test]
    fn mg_req_0199_the_stored_file_holds_two_percentages() {
        let root = workspace::root().unwrap();
        assert!(parse(&workspace::read(&root.join(FILE)).unwrap()).is_ok());
        assert!(parse("lines = 90.0\n").is_err());
        assert!(parse("lines = 90.0\nbranches = 101.0\n").is_err());
    }

    #[test]
    fn mg_req_0199_the_toolchain_is_that_of_the_workflows() {
        let dir = workspace::root().unwrap().join(".github").join("workflows");
        for name in ["ci.yml", "nightly.yml"] {
            let workflow = workspace::read(&dir.join(name)).unwrap();
            assert!(workflow.contains(TOOLCHAIN), "{name} has another toolchain");
        }
    }
}
