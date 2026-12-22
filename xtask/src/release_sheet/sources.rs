//! What the release sheet reads from the repository (MG-REQ-1629.5, .7 and .8).

use std::path::Path;

use super::canonical::{integer, object, text};
use crate::contracts::Semver;
use crate::failure::Failure;
use crate::json::Json;
use crate::workspace;

/// The documents of Menura that Mergus reads (MG-REQ-0217.1): the constant of
/// `mergus-contracts` that holds the name, and the vendored schema.
const READ: [(&str, &str); 3] = [
    ("MENURA_INTEGRITY_CHECKS", "integrity-checks"),
    ("MENURA_VALIDATION_REPORT", "compile-error"),
    ("MENURA_MIGRATION_REPORT", "migration-report"),
];

/// The documents Mergus emits for Menura: the constants that hold the name and the version.
const EMITTED: [(&str, &str); 2] = [
    ("MENURA_CATALOG_SCHEMA", "MENURA_CATALOG_SCHEMA_VERSION"),
    ("MENURA_CATALOG_STATE", "MENURA_CATALOG_STATE_VERSION"),
];

/// The value of the string constant `name` of `mergus-contracts` (MG-REQ-0207).
fn constant(root: &Path, name: &str) -> Result<String, Failure> {
    let path = root.join("crates/mergus-contracts/src/names.rs");
    let start = format!("pub const {name}: &str = \"");
    workspace::read(&path)?
        .lines()
        .find_map(|line| line.strip_prefix(&start)?.strip_suffix("\";"))
        .map(str::to_owned)
        .ok_or_else(|| missing(&path, name))
}

fn missing(path: &Path, what: &str) -> Failure {
    Failure::new(format!("{}: has no `{what}`", workspace::shown(path)))
}

/// `accepts`: Menura, with the range of its pinned release and of the documents Mergus reads.
///
/// # Errors
///
/// Fails when the pin, the next release or the version of a vendored schema cannot be read.
pub(super) fn accepts(root: &Path) -> Result<Json, Failure> {
    let pin = constant(root, "MENURA_VERSION")?;
    let ci = root.join(".github/workflows/ci.yml");
    let next =
        next_version(&workspace::read(&ci)?).ok_or_else(|| missing(&ci, "MENURA_NEXT_VERSION"))?;
    let mut contracts = Vec::new();
    for (name, file) in READ {
        let vendor = root.join("vendor/menura").join(&pin);
        let path = vendor.join(format!("{file}.schema.json"));
        let schema = Json::parse(&workspace::read(&path)?)?;
        let major = schema
            .get("$id")
            .and_then(Json::as_str)
            .and_then(|id| Semver::parse(id.rsplit('/').next()?))
            .ok_or_else(|| missing(&path, "$id` with a version, such as `.../1.0.0"))?
            .major;
        contracts.push(object([
            ("name", text(constant(root, name)?)),
            ("versions", text(major_range(major))),
        ]));
    }
    Ok(Json::Array(vec![object([
        ("module", text("menura")),
        ("versions", text(menura_range(&pin, &next))),
        ("contracts", Json::Array(contracts)),
    ])]))
}

/// The value of `MENURA_NEXT_VERSION` in the workflow `ci.yml`; empty when there is none.
pub(super) fn next_version(ci: &str) -> Option<String> {
    ci.lines()
        .find_map(|line| line.trim().strip_prefix("MENURA_NEXT_VERSION:"))
        .map(|value| value.trim().trim_matches('"').to_owned())
}

/// The range of the pin alone, or from the pin to the next release (MG-REQ-1629.7).
pub(super) fn menura_range(pin: &str, next: &str) -> String {
    if next.is_empty() {
        format!("={pin}")
    } else {
        format!(">={pin}, <={next}")
    }
}

/// The range of every version of the major version `major`.
fn major_range(major: u64) -> String {
    format!(">={major}.0.0, <{}.0.0", major + 1)
}

/// `provides`: every contract under `schemas/`, in its newest major version, and the
/// documents Mergus emits for Menura, sorted by name.
///
/// # Errors
///
/// Fails when a contract has no valid `VERSION` or a constant cannot be read.
pub(super) fn provides(root: &Path) -> Result<Json, Failure> {
    let mut provided = Vec::new();
    for (name, version) in EMITTED {
        provided.push((constant(root, name)?, constant(root, version)?));
    }
    for contract in workspace::sorted_entries(&root.join("schemas"))? {
        if !contract.is_dir() {
            continue;
        }
        let mut newest: Option<Semver> = None;
        for major in workspace::sorted_entries(&contract)? {
            let path = major.join("VERSION");
            let version = Semver::parse(&workspace::read(&path)?)
                .ok_or_else(|| missing(&path, "MAJOR.MINOR.PATCH"))?;
            if newest.is_none_or(|newest| version.major > newest.major) {
                newest = Some(version);
            }
        }
        let newest = newest.ok_or_else(|| missing(&contract, "v1/VERSION"))?;
        let name = contract.file_name().unwrap_or_default().to_string_lossy();
        let version = format!("{}.{}.{}", newest.major, newest.minor, newest.patch);
        provided.push((name.into_owned(), version));
    }
    provided.sort();
    let entry = |(name, version)| object([("name", text(name)), ("version", text(version))]);
    Ok(Json::Array(provided.into_iter().map(entry).collect()))
}

/// `exit_codes`: every code of the table of `contracts/events.md` section 2, a range as one
/// entry per code.
///
/// # Errors
///
/// Fails when the table is absent or a row is not a code or a range with a meaning.
pub(super) fn exit_codes(events: &str) -> Result<Json, Failure> {
    let rows = events
        .lines()
        .skip_while(|line| *line != "## 2. Exit codes")
        .skip(1)
        .take_while(|line| !line.starts_with('#'))
        .filter(|line| line.starts_with('|'))
        .skip(2);
    let mut codes = Vec::new();
    for row in rows {
        let mut cells = row.split('|').skip(1).map(str::trim);
        let range = cells.next().and_then(code_range);
        let meaning = cells.next().filter(|meaning| !meaning.is_empty());
        let (Some((first, last)), Some(meaning)) = (range, meaning) else {
            return Err(Failure::new(format!("not a row of exit codes: {row}")));
        };
        codes.extend(
            (first..=last)
                .map(|code| object([("code", integer(code)), ("meaning", text(meaning))])),
        );
    }
    if codes.is_empty() {
        return Err(Failure::new("no table under `## 2. Exit codes`"));
    }
    Ok(Json::Array(codes))
}

/// The first and last code of a cell such as `3` or `10–19`.
fn code_range(cell: &str) -> Option<(u64, u64)> {
    let (first, last) = cell.split_once(['–', '-']).unwrap_or((cell, cell));
    Some((first.parse().ok()?, last.parse().ok()?))
}

/// `resources` and `fixes_advisories` of `release/sheet.toml` (MG-REQ-1629.8).
///
/// # Errors
///
/// Fails when the file is not TOML, a key is missing or has the wrong type, or there is a
/// key the sheet does not use.
pub(super) fn sheet_toml(content: &str) -> Result<(Json, Json), Failure> {
    let wrong = |what: &str| Failure::new(format!("release/sheet.toml: {what}"));
    let table: toml::Table = content
        .parse()
        .map_err(|error: toml::de::Error| wrong(&error.to_string()))?;
    let resources = table
        .get("resources")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| wrong("has no table `resources`"))?;
    if table.len() != 2 || resources.len() != 2 {
        return Err(wrong(
            "holds only `fixes_advisories`, `resources.memory_mib` and `resources.disk_mib`",
        ));
    }
    let size = |key: &str| {
        resources
            .get(key)
            .and_then(toml::Value::as_integer)
            .and_then(|value| u64::try_from(value).ok())
            .filter(|value| *value > 0)
            .map(integer)
            .ok_or_else(|| wrong(&format!("`resources.{key}` is not a positive integer")))
    };
    let advisories = table
        .get("fixes_advisories")
        .and_then(toml::Value::as_array)
        .and_then(|items| {
            let texts = items.iter().map(|item| item.as_str().map(text));
            texts.collect::<Option<Vec<Json>>>()
        })
        .ok_or_else(|| wrong("`fixes_advisories` is not a list of strings"))?;
    let resources = object([
        ("memory_mib", size("memory_mib")?),
        ("disk_mib", size("disk_mib")?),
    ]);
    Ok((resources, Json::Array(advisories)))
}
