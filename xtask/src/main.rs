//! Repository automation for Mergus, run as `cargo xtask <command>`.
//!
//! Each command runs one check of the specification and exits with a non-zero status when
//! the check fails:
//!
//! - `clippy`: every member inherits the workspace lints, and Clippy passes with
//!   `-D warnings` (MG-REQ-0009, MG-REQ-0171, MG-REQ-0172).
//! - `unsafe`: `unsafe` appears only in FFI crates, behind `// SAFETY:` comments
//!   (MG-REQ-0170).
//! - `missing-docs`: every member inherits the workspace lints, and the documentation builds
//!   with warnings denied (MG-REQ-0175).
//! - `reproducible-build`: two release builds, in two directories, produce the same binary;
//!   with `--base <revision>`, only when the change can alter the build (MG-REQ-0113,
//!   MG-REQ-0108).
//! - `check-boundaries`: the crates respect the boundaries that `cargo metadata` shows
//!   (MG-REQ-0126).
//! - `language`: lists the lines with a letter outside ASCII; it only warns (MG-REQ-0177).
//! - `size`: Rust files and functions stay within the size limits (MG-REQ-0178).
//! - `secrets`: no secret, secret file, build artifact, data file or commented-out code is
//!   tracked (MG-REQ-0179).
//! - `sql-concatenation`: no SQL text is built with formatting macros (MG-REQ-0184).
//! - `typed-sql`: a statement is a value of `SqlText`, and one module quotes names and literals
//!   into it (MG-REQ-0151, MG-REQ-0152).
//! - `crate-docs`: every crate documents its one responsibility (MG-REQ-0115).
//! - `crate-size`: no crate holds more than 10,000 lines of code (MG-REQ-0117).
//! - `error-catalog`: every error code has a complete file in `crates/mergus-cli/errors/`, in
//!   the range of its rules and emitted by a test, and the codes of an area have no gap
//!   (MG-REQ-1335).
//! - `messages`: every text for a person comes from the message files of `locales/`, with the
//!   same keys and variables in each language, and the error catalog is in Spanish too;
//!   `messages-generate` writes the descriptions of the schemas there (MG-REQ-1318).
//! - `doctests`: every public function and trait of the command API and of the contracts has
//!   an example that runs (MG-REQ-0106).
//! - `license-headers`: every member declares its license in `Cargo.toml` (MG-REQ-1747).
//! - `governance-files`: the governance documents exist and are not empty (MG-REQ-1749).
//! - `release-trigger`: only a workflow triggered by a push of tags matching `v*` grants
//!   `contents`, `packages` or `id-token` write permissions (MG-REQ-1715).
//! - `schema-documented`: every key of the project files documents itself in its JSON Schema
//!   (MG-REQ-0385).
//! - `test-levels`: every output has a snapshot, and `tests/slt/` is run end to end
//!   (MG-REQ-0105); `property-tests`: every parser and serializer has a round-trip test
//!   (MG-REQ-0157); `fuzz-targets`: every input from outside has a fuzz target and a corpus
//!   the tests replay (MG-REQ-0158); `nightly`: the nightly workflow runs all of
//!   MG-REQ-0107. `tests/levels.toml` declares them.
//! - `release-notices`: writes the `NOTICES` of the release archive of one target, and
//!   `release-licenses` fails when a component of a release SBOM names no SPDX license
//!   (MG-REQ-1631).
//! - `release-sheet`: writes the release sheet of the Ornis delivery contract C6 1.0 from the
//!   release files and the repository (MG-REQ-1629).
//! - `contracts-generate`: writes the Rust types of every contract from its schema;
//!   `contracts-generated` fails when they are out of date (MG-REQ-0202).
//! - `scope`, `commit-format`, `session-identity`, `independent-review`, `issue-format`,
//!   `pr-format`, `deny-rules`, `repository-settings`: the guards that judge a pull request
//!   (MG-REQ-1730 to MG-REQ-1738). They print their findings and exit with status 1 when
//!   they have one.
//! - `contract-compatibility`: the guard that fails when a pull request changes a schema
//!   incompatibly without a new major version, or without the `VERSION` bump its kind of
//!   change needs (MG-REQ-0204, MG-REQ-0205).
//! - `traceability`: lists the behavior rules without a test, the tests that name no rule and
//!   the rules whose test fails (MG-REQ-0165, MG-REQ-0167).
//! - `owner-queue`: lists the pull requests ready to merge, the `needs-owner` issues and the
//!   merged releases without a tag, through the GitHub REST API (MG-REQ-1713).
//! - `simulation`: runs the invariants under `mergus-sim` over the seeds it is given: 1,000
//!   per pull request, one to replay a failure, or batches for a set time in the release
//!   campaign (MG-REQ-0198).
//! - `mutation`: the mutants of a change are caught by a test or explained, and the full set
//!   keeps its score (MG-REQ-0159).
//! - `coverage`: line and branch coverage do not fall below `coverage.toml` (MG-REQ-0199).
//! - `benchmarks`: every performance target has a benchmark, and none is more than 10 % slower
//!   than at the base (MG-REQ-0109).
//! - `semver-checks`: the public API of the adapter contract does not break that of the last
//!   release (MG-REQ-1549).
//! - `ui`: the code, the tests and the budgets of the interface (MG-REQ-1437, MG-REQ-1438);
//!   `ui-embedded`: its build is reproducible and the binary holds it (MG-REQ-1436).
//! - `ci`: runs, in order, every blocking check that needs no GitHub API; with
//!   `--part <part>`, one of the parts that CI runs as parallel jobs (MG-REQ-0166).

#![forbid(unsafe_code)]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0130: `xtask` is repository automation, not product code; it reads files, \
              runs `cargo` and `git` and reads its arguments directly (spec-defect #37)"
)]

mod benchmarks;
mod boundaries;
mod ci;
mod ci_parts;
mod content;
mod contracts;
mod coverage;
mod crate_docs;
mod crate_size;
mod doctests;
mod error_catalog;
mod governance_files;
mod guards;
mod levels;
mod license;
mod lints;
mod messages;
mod mutation;
mod release_notices;
mod release_sheet;
mod release_trigger;
mod reproducible;
mod schema_documented;
#[cfg(test)]
mod secrets_door;
mod semver;
mod simulation;
#[cfg(test)]
mod single_writers;
#[cfg(test)]
#[path = "../../crates/mergus-repo/tests/support/mod.rs"]
mod support;
mod traceability;
mod typed_sql;
mod ui;
mod unsafe_code;

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use mergus_repo::{cargo, failure, json, metadata, revision, workspace};

use failure::Failure;

const USAGE: &str = "usage: cargo xtask <clippy|unsafe|missing-docs|reproducible-build|\
     check-boundaries|language|size|secrets|sql-concatenation|typed-sql|crate-docs|crate-size|\
     doctests|error-catalog|messages|messages-generate|license-headers|governance-files|\
     release-trigger|test-levels|\
     property-tests|fuzz-targets|nightly|release-notices|release-licenses|release-sheet|contracts-generate|\
     contracts-generated|schema-documented|scope|commit-format|contract-compatibility|\
     session-identity|independent-review|issue-format|pr-format|deny-rules|repository-settings|\
     traceability|owner-queue|simulation|mutation|coverage|benchmarks|semver-checks|\
     ui|ui-embedded|ci>";

fn main() -> Result<ExitCode, Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = args
        .split_first()
        .map_or(("", &[][..]), |(command, rest)| (command.as_str(), rest));
    match slow_check(command) {
        Some(check) => {
            let found = check(&workspace::root()?, rest, &revision::execute)?;
            report_warning(&found);
            Ok(ExitCode::SUCCESS)
        }
        None => dispatch(command, rest),
    }
}

/// A check too slow for `ci`, which CI runs in a job of its own: it takes the root of the
/// workspace, its arguments and what runs a program, and returns what it found.
type SlowCheck = fn(&Path, &[String], revision::Program<'_>) -> Result<String, Failure>;

/// The slow check named `command`.
fn slow_check(command: &str) -> Option<SlowCheck> {
    let checks: [(&str, SlowCheck); 7] = [
        ("reproducible-build", reproducible::run),
        ("mutation", mutation::run),
        ("coverage", coverage::run),
        ("benchmarks", benchmarks::run),
        ("semver-checks", semver::run),
        ("ui", ui::run),
        ("ui-embedded", ui::embedded),
    ];
    checks
        .into_iter()
        .find_map(|(name, check)| (name == command).then_some(check))
}

/// Runs any other command with its arguments.
fn dispatch(command: &str, rest: &[String]) -> Result<ExitCode, Failure> {
    match command {
        "scope" => guards::run(guards::SCOPE, rest),
        "commit-format" => guards::run(guards::COMMIT_FORMAT, rest),
        "session-identity" => guards::run(guards::SESSION_IDENTITY, rest),
        "independent-review" => guards::run(guards::INDEPENDENT_REVIEW, rest),
        "issue-format" => guards::run(guards::ISSUE_FORMAT, rest),
        "pr-format" => guards::run(guards::PR_FORMAT, rest),
        "contract-compatibility" => guards::run(guards::CONTRACT_COMPATIBILITY, rest),
        "deny-rules" => guards::run_deny_rules(rest),
        "owner-queue" => guards::run_owner_queue(rest),
        "repository-settings" => guards::run_repository_settings(rest),
        "traceability" => traceability::run(rest),
        "release-notices" => release_notices::run(rest).map(|()| ExitCode::SUCCESS),
        "release-licenses" => release_notices::check_sboms(rest).map(|()| ExitCode::SUCCESS),
        "release-sheet" => release_sheet::run(rest).map(|()| ExitCode::SUCCESS),
        "simulation" => simulation::run(rest).map(|()| ExitCode::SUCCESS),
        "ci" => ci::run(rest),
        _ => check(command).map(|()| ExitCode::SUCCESS),
    }
}

/// Runs a check of the working tree.
fn check(command: &str) -> Result<(), Failure> {
    let root = workspace::root()?;
    match command {
        "clippy" => clippy(&root),
        "unsafe" => unsafe_code::check(&root, &workspace::members(&root)?),
        "missing-docs" => missing_docs(&root),
        // `reproducible-build` is one of `slow_check`.
        "check-boundaries" => boundaries::check(&root),
        "language" => language(&root),
        "size" => content::check(&root, content::SIZE),
        "secrets" => content::check(&root, content::SECRETS),
        "sql-concatenation" => content::check(&root, content::SQL_CONCATENATION),
        "typed-sql" => content::check(&root, typed_sql::TYPED_SQL),
        "crate-docs" => crate_docs::check(&root),
        "crate-size" => crate_size::check(&root),
        "doctests" => content::check(&root, doctests::DOCTESTS),
        "error-catalog" => error_catalog::check(&root),
        "messages" => messages::check(&root),
        "messages-generate" => messages::generate(&root),
        "license-headers" => license::check(&root),
        "governance-files" => governance_files::check(&root),
        "release-trigger" => release_trigger::check(&root),
        "test-levels" => levels::test_levels(&root),
        "property-tests" => levels::property_tests(&root),
        "fuzz-targets" => levels::fuzz_targets(&root),
        "nightly" => levels::nightly(&root),
        "contracts-generate" => contracts::generate(&root),
        "contracts-generated" => contracts::check(&root),
        "schema-documented" => schema_documented::check(&root),
        _ => Err(Failure::new(USAGE)),
    }
}

fn clippy(root: &Path) -> Result<(), Failure> {
    lints::check("clippy", &workspace::members(root)?)?;
    let args = [
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ];
    cargo::run(root, &args, &[])
}

/// The command of the `missing-docs` step. `--lib --bins` are the targets `cargo doc` documents
/// by itself. No member has an example: `--examples` is there because it makes Cargo count the
/// development dependencies, as `clippy` and the tests do. Without them `syn` has fewer
/// features, so every crate above it, DuckDB included, is built a second time.
const DOC: [&str; 7] = [
    "doc",
    "--workspace",
    "--no-deps",
    "--locked",
    "--lib",
    "--bins",
    "--examples",
];

fn missing_docs(root: &Path) -> Result<(), Failure> {
    lints::check("missing-docs", &workspace::members(root)?)?;
    let flags = OsString::from("-D warnings");
    cargo::run(root, &DOC, &[("RUSTDOCFLAGS", &flags)])
}

/// Prints the findings of the `language` check on standard error, and always succeeds, even
/// when the files cannot be listed (MG-REQ-0177).
fn language(root: &Path) -> Result<(), Failure> {
    match content::warnings(root, content::LANGUAGE) {
        Ok(findings) => findings
            .iter()
            .for_each(|finding| report_warning(&finding.to_string())),
        Err(failure) => report_warning(&format!("{failure:?}")),
    }
    Ok(())
}

/// Prints one warning on standard error.
#[expect(
    clippy::print_stderr,
    reason = "MG-REQ-0177: the `language` check reports warnings without failing, so it \
              prints them itself; xtask is a developer tool, not a crate that logs"
)]
fn report_warning(warning: &str) {
    eprintln!("{warning}");
}

#[cfg(test)]
mod tests {
    use super::{DOC, check, missing_docs, slow_check};
    use crate::failure::Failure;
    use crate::revision::Ran;

    /// The documentation of every library and program, with the dependencies `clippy` and the
    /// tests already built.
    #[test]
    fn mg_req_0175_the_documentation_builds_no_dependency_again() {
        for flag in ["--workspace", "--lib", "--bins", "--examples"] {
            assert!(DOC.contains(&flag), "{flag}");
        }
    }

    #[test]
    fn mg_req_0175_a_folder_without_a_workspace_fails() {
        let folder = format!("mergus-xtask-{}-no-workspace", std::process::id());
        assert!(missing_docs(&std::env::temp_dir().join(folder)).is_err());
    }

    /// Each slow check is a command, a recipe of the `justfile` and a job of `ci.yml`.
    #[test]
    fn mg_req_1727_the_slow_checks_are_commands_and_jobs() {
        let root = crate::workspace::root().unwrap();
        let read = |parts: &[&str]| {
            let path = parts
                .iter()
                .fold(root.clone(), |path, part| path.join(part));
            crate::workspace::read(&path).unwrap()
        };
        let justfile = read(&["justfile"]);
        let workflow = read(&[".github", "workflows", "ci.yml"]);
        let args = ["--no-such-argument".to_owned()];
        for name in [
            "reproducible-build",
            "mutation",
            "coverage",
            "benchmarks",
            "semver-checks",
            "ui",
            "ui-embedded",
        ] {
            let failure = slow_check(name).unwrap()(&root, &args, &|_| -> Result<Ran, Failure> {
                panic!("nothing runs")
            });
            let usage = format!("{:?}", failure.unwrap_err());
            assert!(
                usage.starts_with(&format!("usage: cargo xtask {name}")),
                "{usage}"
            );
            assert!(
                justfile.contains(&format!("\n    cargo xtask {name}")),
                "{name}"
            );
            assert!(
                workflow.contains(&format!("\n        run: cargo xtask {name}")),
                "{name}"
            );
        }
        assert!(slow_check("ci").is_none());
    }

    #[test]
    fn mg_req_1727_an_unknown_command_fails() {
        let failure = check("no-such-check").unwrap_err();
        assert!(format!("{failure:?}").starts_with("usage: cargo xtask <"));
    }

    /// Whatever the check finds, its name is a command.
    #[test]
    fn mg_req_0117_the_size_of_the_crates_is_a_command() {
        if let Err(failure) = check("crate-size") {
            let failure = format!("{failure:?}");
            assert!(!failure.starts_with("usage"), "{failure}");
        }
    }

    #[test]
    fn mg_req_0106_the_examples_of_the_entry_points_are_a_command() {
        check("doctests").unwrap();
    }
}
