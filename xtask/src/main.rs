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
//! - `reproducible-build`: two release builds produce identical binaries (MG-REQ-0113).
//! - `check-boundaries`: the crates respect the boundaries that `cargo metadata` shows
//!   (MG-REQ-0126).
//! - `language`: lists the lines with a letter outside ASCII; it only warns (MG-REQ-0177).
//! - `size`: Rust files and functions stay within the size limits (MG-REQ-0178).
//! - `secrets`: no secret, secret file, build artifact, data file or commented-out code is
//!   tracked (MG-REQ-0179).
//! - `sql-concatenation`: no SQL text is built with formatting macros (MG-REQ-0184).
//! - `crate-docs`: every crate documents its one responsibility (MG-REQ-0115).
//! - `error-catalog`: every error code has a complete file in `crates/mergus-cli/errors/`, in
//!   the range of its rules and emitted by a test, and the codes of an area have no gap
//!   (MG-REQ-1335).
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
//! - `ci`: runs, in order, every blocking check that needs no GitHub API; with
//!   `--part <part>`, one of the parts that CI runs as parallel jobs (MG-REQ-0166).

#![forbid(unsafe_code)]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0130: `xtask` is repository automation, not product code; it reads files, \
              runs `cargo` and `git` and reads its arguments directly (spec-defect #37)"
)]

mod boundaries;
mod cargo;
mod ci;
mod ci_parts;
mod content;
mod contracts;
mod crate_docs;
mod error_catalog;
mod failure;
mod governance_files;
mod guards;
mod json;
mod levels;
mod license;
mod lints;
mod metadata;
mod release_notices;
mod release_sheet;
mod release_trigger;
mod reproducible;
mod schema_documented;
#[cfg(test)]
mod secrets_door;
mod simulation;
#[cfg(test)]
mod single_writers;
mod traceability;
mod unsafe_code;
mod workspace;

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use failure::Failure;

const USAGE: &str = "usage: cargo xtask <clippy|unsafe|missing-docs|reproducible-build|\
     check-boundaries|language|size|secrets|sql-concatenation|crate-docs|error-catalog|\
     license-headers|governance-files|release-trigger|test-levels|property-tests|\
     fuzz-targets|nightly|release-notices|release-licenses|release-sheet|contracts-generate|\
     contracts-generated|schema-documented|scope|commit-format|contract-compatibility|\
     session-identity|independent-review|issue-format|pr-format|deny-rules|repository-settings|\
     traceability|owner-queue|simulation|ci>";

fn main() -> Result<ExitCode, Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = args
        .split_first()
        .map_or(("", &[][..]), |(command, rest)| (command.as_str(), rest));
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
        "reproducible-build" => reproducible::check(&root),
        "check-boundaries" => boundaries::check(&root),
        "language" => language(&root),
        "size" => content::check(&root, content::SIZE),
        "secrets" => content::check(&root, content::SECRETS),
        "sql-concatenation" => content::check(&root, content::SQL_CONCATENATION),
        "crate-docs" => crate_docs::check(&root),
        "error-catalog" => error_catalog::check(&root),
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

fn missing_docs(root: &Path) -> Result<(), Failure> {
    lints::check("missing-docs", &workspace::members(root)?)?;
    let flags = OsString::from("-D warnings");
    let args = ["doc", "--workspace", "--no-deps", "--locked"];
    cargo::run(root, &args, &[("RUSTDOCFLAGS", &flags)])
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
