//! The test levels of `verification/quality-gates.md`, as `tests/levels.toml` declares them:
//! `test-levels` (MG-REQ-0105), `nightly` (MG-REQ-0107), `property-tests` (MG-REQ-0157) and
//! `fuzz-targets` (MG-REQ-0158).
//!
//! The `test` step runs the tests and gives their result. These checks fail when a level lost
//! what it must cover: an output without a snapshot, a parser without a round-trip test, an
//! input without a fuzz target, a corpus or a replay, or a nightly run that leaves one out.

mod document;
mod nightly;
mod scan;
#[cfg(test)]
mod tests;
mod workflows;

use std::collections::BTreeSet;
use std::path::Path;

use crate::failure::Failure;
use crate::workspace;
use document::{Absence, Input, Levels, TestAt};

/// The outputs MG-REQ-0105 compares with snapshots.
const OUTPUTS: [&str; 6] = [
    "catalog",
    "cli-output",
    "diagnostics",
    "events",
    "manifest",
    "plan",
];

/// The inputs MG-REQ-0158 names.
const INPUTS: [&str; 8] = [
    "arrow-python",
    "json-http",
    "json-mcp",
    "json-stdin",
    "menura-documents",
    "project-toml",
    "selectors",
    "user-toml",
];

/// What a property test would write to run fewer cases than the level asks for.
const FIXED_CASES: [&str; 4] = ["with_cases", "cases:", "ProptestConfig", "proptest_config"];

/// The `test-levels` check.
///
/// # Errors
///
/// Fails when an output has no snapshot or `tests/slt/` is not run, or if a file cannot be
/// read.
pub(crate) fn test_levels(root: &Path) -> Result<(), Failure> {
    let levels = document::read(root)?;
    let mut problems = missing("snapshot", &OUTPUTS, levels.snapshots.iter().map(|s| &s.0));
    for (output, at) in &levels.snapshots {
        let Some(body) = test_body(root, at, &mut problems)? else {
            continue;
        };
        let names = snapshot_names(&body);
        if names.is_empty() {
            problems.push(format!(
                "MG-REQ-0105: `{}` compares no `insta` snapshot of `{output}`",
                at.test
            ));
        }
        for name in names {
            if !snapshot_exists(root, at, &name)? {
                problems.push(format!(
                    "MG-REQ-0105: the snapshot `{name}` of `{output}` is not committed"
                ));
            }
        }
    }
    problems.extend(slt_problems(root, &levels)?);
    Failure::from_problems("test-levels", &problems)
}

/// The `property-tests` check.
///
/// # Errors
///
/// Fails when a parser or a serializer has no round-trip test, or if a file cannot be read.
pub(crate) fn property_tests(root: &Path) -> Result<(), Failure> {
    let levels = document::read(root)?;
    let mut problems = Vec::new();
    let public = scan::parsing_functions(root)?;
    let listed: BTreeSet<&String> = levels.parsers.iter().map(|(name, _)| name).collect();
    for function in &public {
        if !listed.contains(function) {
            problems.push(format!(
                "MG-REQ-0157: the public parsing function `{function}` is not in \
                 tests/levels.toml with its round-trip test"
            ));
        }
    }
    for (function, at) in &levels.parsers {
        if !public.contains(function) && !scan::exists(root, function)? {
            problems.push(format!(
                "MG-REQ-0157: `{function}` of tests/levels.toml is not a function of its crate"
            ));
        }
        if let Some(body) = test_body(root, at, &mut problems)? {
            problems.extend(property_problems(root, function, at, &body)?);
        }
    }
    problems.sort();
    problems.dedup();
    Failure::from_problems("property-tests", &problems)
}

/// The problems of the test `at`, whose text is `body`, as the property test of `function`.
fn property_problems(
    root: &Path,
    function: &str,
    at: &TestAt,
    body: &str,
) -> Result<Vec<String>, Failure> {
    let file = workspace::read(&root.join(&at.file))?;
    let mut problems = Vec::new();
    if !scan::in_proptest(&file, &at.test) {
        problems.push(format!(
            "MG-REQ-0157: `{}` is not in a `proptest!` block",
            at.test
        ));
    }
    let called = function.rsplit("::").next().unwrap_or(function);
    let owner = function.rsplit("::").nth(1).unwrap_or_default();
    let named = body.contains(called) && (owner.starts_with("mergus_") || file.contains(owner));
    if !named {
        problems.push(format!(
            "MG-REQ-0157: `{}` does not call `{function}`",
            at.test
        ));
    }
    if let Some(fixed) = FIXED_CASES.iter().find(|fixed| file.contains(**fixed)) {
        problems.push(format!(
            "MG-REQ-0157: `{}` sets its own number of cases with `{fixed}`; `PROPTEST_CASES` \
             sets it",
            at.file
        ));
    }
    Ok(problems)
}

/// The `fuzz-targets` check.
///
/// # Errors
///
/// Fails when an input has no fuzz target, no corpus or no replay, or if a file cannot be
/// read.
pub(crate) fn fuzz_targets(root: &Path) -> Result<(), Failure> {
    let levels = document::read(root)?;
    let mut problems = missing("input", &INPUTS, levels.inputs.iter().map(|i| &i.name));
    let declared = document::fuzz_bins(root)?;
    let mut used = BTreeSet::new();
    for input in &levels.inputs {
        match &input.target {
            Ok((target, replay)) => {
                used.insert(target.clone());
                if !declared.contains(target) {
                    problems.push(format!(
                        "MG-REQ-0158: `{}` names the target `{target}`, which fuzz/Cargo.toml \
                         does not have",
                        input.name
                    ));
                }
                problems.extend(corpus_problems(root, target, replay)?);
            }
            Err(absence) => problems.extend(absence_problems(root, input, absence)?),
        }
    }
    for target in declared.difference(&used) {
        problems.push(format!(
            "MG-REQ-0158: no input of tests/levels.toml names the fuzz target `{target}`"
        ));
    }
    Failure::from_problems("fuzz-targets", &problems)
}

/// The problems of the corpus of `target` and of `replay`, the test that replays it.
fn corpus_problems(root: &Path, target: &str, replay: &TestAt) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    let corpus = root.join("fuzz").join("corpus").join(target);
    if !corpus.is_dir() || workspace::sorted_entries(&corpus)?.is_empty() {
        problems.push(format!(
            "MG-REQ-0158: fuzz/corpus/{target}/ has no versioned input"
        ));
    }
    if let Some(body) = test_body(root, replay, &mut problems)?
        && !body.contains(&format!("\"{target}\""))
    {
        problems.push(format!(
            "MG-REQ-0158: `{}` does not replay the corpus \"{target}\"",
            replay.test
        ));
    }
    Ok(problems)
}

/// The problems of an input declared absent: the product reads it now.
fn absence_problems(root: &Path, input: &Input, absence: &Absence) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    if absence.reason.is_empty() {
        problems.push(format!(
            "MG-REQ-0158: `{}` has neither a target nor the reason it is absent",
            input.name
        ));
    }
    for member in workspace::members(root)? {
        let reads = member.name.contains(&absence.until_crate) && !absence.until_crate.is_empty();
        let names = !absence.until_code.is_empty()
            && member.dir.join("src").is_dir()
            && scan::code_has(&member.dir.join("src"), &absence.until_code)?;
        if member.name != "xtask" && (reads || names) {
            problems.push(format!(
                "MG-REQ-0158: `{}` is declared absent, but `{}` reads it; give it a fuzz target",
                input.name, member.name
            ));
        }
    }
    Ok(problems)
}

/// The `nightly` check.
///
/// # Errors
///
/// Fails when `.github/workflows/nightly.yml` leaves out something MG-REQ-0107 asks for, when
/// a workflow is not valid YAML, or if a file cannot be read.
pub(crate) fn nightly(root: &Path) -> Result<(), Failure> {
    let dir = root.join(".github").join("workflows");
    let text = workspace::read(&dir.join("nightly.yml"))?;
    let mut problems = nightly::problems(&text, &document::fuzz_bins(root)?);
    for path in workspace::sorted_entries(&dir)? {
        problems.extend(workflows::problems(
            &workspace::show(root, &path),
            &workspace::read(&path)?,
        ));
    }
    Failure::from_problems("nightly", &problems)
}

/// The names of `wanted` that `found` does not have, and those it has and are not wanted.
fn missing<'a>(
    kind: &str,
    wanted: &[&str],
    found: impl Iterator<Item = &'a String>,
) -> Vec<String> {
    let found: BTreeSet<&str> = found.map(String::as_str).collect();
    let wanted: BTreeSet<&str> = wanted.iter().copied().collect();
    let absent = wanted.difference(&found).map(|name| (name, "has no"));
    let unknown = found
        .difference(&wanted)
        .map(|name| (name, "has an unknown"));
    absent
        .chain(unknown)
        .map(|(name, what)| format!("tests/levels.toml {what} [[{kind}]] `{name}`"))
        .collect()
}

/// The text of the test `at`; a problem when it does not exist or never runs.
fn test_body(
    root: &Path,
    at: &TestAt,
    problems: &mut Vec<String>,
) -> Result<Option<String>, Failure> {
    let path = root.join(&at.file);
    let found = if path.is_file() {
        scan::test(&workspace::read(&path)?, &at.test)
    } else {
        None
    };
    if found.is_none() {
        problems.push(format!(
            "tests/levels.toml: `{}` is not a test of {} that runs",
            at.test, at.file
        ));
    }
    Ok(found)
}

/// The names given to `assert_snapshot!` in `body`.
fn snapshot_names(body: &str) -> Vec<String> {
    body.split("assert_snapshot!(")
        .skip(1)
        .filter_map(|rest| rest.trim_start().strip_prefix('"')?.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// Whether the snapshot `name` of the test `at` is a file with some content.
fn snapshot_exists(root: &Path, at: &TestAt, name: &str) -> Result<bool, Failure> {
    let Some(dir) = root
        .join(&at.file)
        .parent()
        .map(|dir| dir.join("snapshots"))
    else {
        return Ok(false);
    };
    if !dir.is_dir() {
        return Ok(false);
    }
    let end = format!("__{name}.snap");
    for path in workspace::sorted_entries(&dir)? {
        if path.to_string_lossy().ends_with(&end) {
            let text = workspace::read(&path)?;
            let shown = text.splitn(3, "---").nth(2).unwrap_or_default();
            return Ok(!shown.trim().is_empty());
        }
    }
    Ok(false)
}

/// The problems of the cases of `tests/slt/`: each is a directory with a project and the
/// `.slt` file of its name, which asks at least one query.
fn slt_problems(root: &Path, levels: &Levels) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    test_body(root, &levels.slt, &mut problems)?;
    let dir = root.join("tests").join("slt");
    let cases = if dir.is_dir() {
        workspace::sorted_entries(&dir)?
    } else {
        Vec::new()
    };
    if cases.is_empty() {
        problems.push("MG-REQ-0105: tests/slt/ has no case".to_owned());
    }
    for case in cases {
        let name = workspace::show(&dir, &case);
        let file = case.join(format!("{name}.slt"));
        let asks = file.is_file() && workspace::read(&file)?.contains("\nquery ");
        if !asks || !case.join("code/project.toml").is_file() {
            problems.push(format!(
                "MG-REQ-0105: tests/slt/{name} is not a project with a file {name}.slt that \
                 asks a query"
            ));
        }
    }
    Ok(problems)
}
