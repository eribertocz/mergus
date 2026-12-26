//! The checks of the interface: `cargo xtask ui`, its code, tests and budgets (MG-REQ-1437,
//! MG-REQ-1438), and `cargo xtask ui-embedded`, its files inside the binary (MG-REQ-1436).
//!
//! Both run the scripts of `ui/package.json` with the Node of `ui/.node-version`. With
//! `--base <revision>` they do so only when the change since that commit reaches the interface.

#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::failure::Failure;
use crate::revision;
use crate::revision::Program;
use crate::workspace;

/// What `ui` runs, in order: the arguments of each `npm`.
const UI: [&[&str]; 9] = [
    &["ci"],
    &["run", "libraries"],
    &["audit", "--omit=dev", "--audit-level=high"],
    &["run", "types"],
    &["run", "lint"],
    &["run", "unit"],
    &["run", "build"],
    &["run", "dist"],
    &["run", "browser"],
];

/// What `ui-embedded` runs before it builds the crate that holds the files.
const EMBEDDED: [&[&str]; 3] = [
    &["ci"],
    &["run", "build"],
    &["run", "dist", "--", "--twice"],
];

/// The tests of the crate that holds the files.
const TESTS: [&str; 4] = ["test", "--locked", "--package", "mergus-http"];

/// Runs the check `ui`.
///
/// # Errors
///
/// Fails if an argument is wrong or a step fails.
pub(crate) fn run(root: &Path, args: &[String], program: Program<'_>) -> Result<String, Failure> {
    match args {
        [] => {}
        [flag, base] if flag == "--base" => {
            if !changed(root, base)? {
                return Ok("ui: the change does not reach the interface".to_owned());
            }
        }
        _ => return Err(Failure::new("usage: cargo xtask ui [--base <revision>]")),
    }
    npm(root, &UI, program)?;
    Ok("ui: every step passed".to_owned())
}

/// Runs the check `ui-embedded`: of the build and the crate, or, with `--binary <file>`, of a
/// binary against the `ui/dist/` that is there.
///
/// # Errors
///
/// Fails if an argument is wrong, a step fails, or the binary does not hold those files.
pub(crate) fn embedded(
    root: &Path,
    args: &[String],
    program: Program<'_>,
) -> Result<String, Failure> {
    match args {
        [] => {}
        [flag, base] if flag == "--base" => {
            if !changed(root, base)? {
                return Ok("ui-embedded: the change does not reach the interface".to_owned());
            }
        }
        [flag, binary] if flag == "--binary" => {
            let dist = root.join("ui").join("dist");
            return holds(&dist, Path::new(binary));
        }
        _ => {
            return Err(Failure::new(
                "usage: cargo xtask ui-embedded [--base <revision> | --binary <file>]",
            ));
        }
    }
    npm(root, &EMBEDDED, program)?;
    execute(
        Command::new("cargo").args(TESTS).current_dir(root),
        &TESTS,
        program,
    )?;
    Ok("ui-embedded: the program holds the files of `ui/dist/`".to_owned())
}

/// Whether the change since `base` touches the interface, its texts, or the crate that holds it
/// and its API document.
fn changed(root: &Path, base: &str) -> Result<bool, Failure> {
    let files = revision::changed_files(root, base)?;
    Ok(files.iter().any(|path| reaches(path)))
}

fn reaches(path: &str) -> bool {
    let texts = path
        .strip_prefix("locales/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(_, rest)| rest.starts_with("ui/"));
    let checks = ["xtask/src/ui/", ".github/workflows/ci.yml"];
    texts
        || path.starts_with("ui/")
        || path.starts_with("crates/mergus-http/")
        || checks.iter().any(|check| path.starts_with(check))
}

/// Runs each `npm` of `steps` in `ui/` and stops at the first that fails.
fn npm(root: &Path, steps: &[&[&str]], program: Program<'_>) -> Result<(), Failure> {
    // On Windows `npm` is a script, which only its whole name starts.
    let name = if cfg!(windows) { "npm.cmd" } else { "npm" };
    for args in steps {
        let mut command = Command::new(name);
        command.args(*args).current_dir(root.join("ui"));
        execute(&mut command, args, program)?;
    }
    Ok(())
}

/// Runs `command`, whose arguments are `args`.
fn execute(command: &mut Command, args: &[&str], program: Program<'_>) -> Result<(), Failure> {
    let name = command.get_program().to_string_lossy().into_owned();
    match program(command.stdout(Stdio::inherit()))?.code {
        Some(0) => Ok(()),
        code => Err(Failure::new(format!(
            "`{name} {}` failed: {code:?}",
            args.join(" ")
        ))),
    }
}

/// Whether `binary` holds the files of `dist` and no others.
fn holds(dist: &Path, binary: &Path) -> Result<String, Failure> {
    let mut files = Vec::new();
    if dist.is_dir() {
        collect(dist, "", &mut files)?;
    }
    if !files.iter().any(|(path, _)| path == "index.html") {
        return Err(Failure::new(
            "check `ui-embedded` failed: there is no `ui/dist/`; run `just ui`",
        ));
    }
    let program = fs::read(binary).map_err(|error| Failure::io(binary, &error))?;
    if !contains(&program, &block(&mut files)) {
        return Err(Failure::new(format!(
            "check `ui-embedded` failed: {} does not hold the {} files of `ui/dist/` \
             (MG-REQ-1436.2)",
            workspace::shown(binary),
            files.len()
        )));
    }
    Ok(format!(
        "ui-embedded: the binary holds the {} files of `ui/dist/`",
        files.len()
    ))
}

/// The block that `crates/mergus-http/build.rs` embeds: each file, sorted by path, after its path
/// and its length.
fn block(files: &mut [(String, Vec<u8>)]) -> Vec<u8> {
    files.sort();
    let mut block = Vec::new();
    for (path, bytes) in files {
        block.extend_from_slice(format!("{path}\n{}\n", bytes.len()).as_bytes());
        block.extend_from_slice(bytes);
    }
    block
}

/// Adds the files of `folder`, by their path from the first folder with `/` between names.
fn collect(folder: &Path, prefix: &str, files: &mut Vec<(String, Vec<u8>)>) -> Result<(), Failure> {
    for entry in workspace::sorted_entries(folder)? {
        let name = entry.file_name().unwrap_or_default().to_string_lossy();
        let path = format!("{prefix}{name}");
        if entry.is_dir() {
            collect(&entry, &format!("{path}/"), files)?;
        } else {
            let bytes = fs::read(&entry).map_err(|error| Failure::io(&entry, &error))?;
            files.push((path, bytes));
        }
    }
    Ok(())
}

/// Whether `bytes` has `part`, which is not empty. It looks for the start of `part` first: a
/// binary has over 100 MB.
fn contains(bytes: &[u8], part: &[u8]) -> bool {
    let Some(first) = part.first() else {
        return false;
    };
    let starts = bytes.iter().enumerate().filter(|(_, byte)| *byte == first);
    starts
        .map(|(start, _)| start)
        .any(|start| bytes[start..].starts_with(part))
}
