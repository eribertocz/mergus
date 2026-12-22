//! `tests/levels.toml` and the targets of `fuzz/Cargo.toml`.

use std::collections::BTreeSet;
use std::path::Path;

use toml::{Table, Value};

use crate::failure::Failure;
use crate::workspace;

/// A test, by its file from the root of the repository and its function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TestAt {
    pub(crate) file: String,
    pub(crate) test: String,
}

/// Why an input has no target, and what shows that it needs one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Absence {
    pub(crate) reason: String,
    /// Part of the name of a crate that would read the input; empty when none tells.
    pub(crate) until_crate: String,
    /// Code that would read the input; empty when none tells.
    pub(crate) until_code: String,
}

/// An input Mergus reads from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Input {
    pub(crate) name: String,
    /// Its fuzz target and the test that replays its corpus, or why it has none.
    pub(crate) target: Result<(String, TestAt), Absence>,
}

/// What `tests/levels.toml` declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Levels {
    /// The test that compares each output with its snapshots.
    pub(crate) snapshots: Vec<(String, TestAt)>,
    /// The test that runs `tests/slt/`.
    pub(crate) slt: TestAt,
    /// The round-trip test of each parser and serializer.
    pub(crate) parsers: Vec<(String, TestAt)>,
    pub(crate) inputs: Vec<Input>,
}

/// Reads `tests/levels.toml` of the repository at `root`.
///
/// # Errors
///
/// Fails if the file cannot be read or misses a key.
pub(crate) fn read(root: &Path) -> Result<Levels, Failure> {
    parse(&workspace::read(&root.join("tests").join("levels.toml"))?)
}

/// The names of the targets of `fuzz/Cargo.toml`.
///
/// # Errors
///
/// Fails if the file cannot be read or is not TOML.
pub(crate) fn fuzz_bins(root: &Path) -> Result<BTreeSet<String>, Failure> {
    let manifest = table(&workspace::read(&root.join("fuzz").join("Cargo.toml"))?)?;
    entries(&manifest, "bin")
        .iter()
        .map(|bin| text(bin, "name"))
        .collect()
}

/// Parses the text of `tests/levels.toml`.
///
/// # Errors
///
/// Fails if it is not TOML or misses a key.
pub(crate) fn parse(document: &str) -> Result<Levels, Failure> {
    let root = table(document)?;
    let named = |list: &str, key: &str| -> Result<Vec<(String, TestAt)>, Failure> {
        entries(&root, list)
            .iter()
            .map(|entry| Ok((text(entry, key)?, test_at(entry)?)))
            .collect()
    };
    let slt = root
        .get("slt")
        .and_then(Value::as_table)
        .ok_or_else(|| Failure::new("tests/levels.toml has no table [slt]"))?;
    Ok(Levels {
        snapshots: named("snapshot", "output")?,
        slt: test_at(slt)?,
        parsers: named("parser", "function")?,
        inputs: entries(&root, "input")
            .iter()
            .map(input)
            .collect::<Result<_, _>>()?,
    })
}

fn table(document: &str) -> Result<Table, Failure> {
    document
        .parse()
        .map_err(|error| Failure::new(format!("not TOML: {error}")))
}

/// The tables of the array `[[name]]`.
fn entries(table: &Table, name: &str) -> Vec<Table> {
    let found = table.get(name).and_then(Value::as_array);
    let tables = found.into_iter().flatten().filter_map(Value::as_table);
    tables.cloned().collect()
}

fn input(entry: &Table) -> Result<Input, Failure> {
    let optional = |key: &str| text(entry, key).unwrap_or_default();
    let target = if entry.contains_key("target") {
        Ok((text(entry, "target")?, test_at(entry)?))
    } else {
        Err(Absence {
            reason: optional("absent"),
            until_crate: optional("until_crate"),
            until_code: optional("until_code"),
        })
    };
    Ok(Input {
        name: text(entry, "name")?,
        target,
    })
}

fn test_at(entry: &Table) -> Result<TestAt, Failure> {
    Ok(TestAt {
        file: text(entry, "file")?,
        test: text(entry, "test")?,
    })
}

fn text(entry: &Table, key: &str) -> Result<String, Failure> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Failure::new(format!("an entry has no text `{key}`: {entry:?}")))
}
