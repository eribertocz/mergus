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
/// Fails when the pin or the version of a vendored schema cannot be read.
pub(super) fn accepts(root: &Path) -> Result<Json, Failure> {
    let pin = constant(root, "MENURA_VERSION")?;
    let version = Semver::parse(&pin).ok_or_else(|| missing(root, "MENURA_VERSION"))?;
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
        ("versions", text(menura_range(version.major, &pin))),
        ("contracts", Json::Array(contracts)),
    ])]))
}

/// The range the program accepts: the pin, of the major version `major`, and every later release
/// of it (MG-REQ-1629.7, MG-REQ-0221.4).
pub(super) fn menura_range(major: u64, pin: &str) -> String {
    format!(">={pin}, <{}.0.0", major + 1)
}

/// The range of every version of the major version `major`.
fn major_range(major: u64) -> String {
    format!(">={major}.0.0, <{}.0.0", major + 1)
}

/// `provides`: every contract under `schemas/`, in each major version, all of which this release
/// writes (a manifest is of version 1 with metrics and 2 without, MG-REQ-0220), and the documents Mergus emits for Menura, sorted by name.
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
        let name = contract.file_name().unwrap_or_default().to_string_lossy();
        let majors = provided.len();
        for major in workspace::sorted_entries(&contract)? {
            let path = major.join("VERSION");
            let version = Semver::parse(&workspace::read(&path)?)
                .ok_or_else(|| missing(&path, "MAJOR.MINOR.PATCH"))?;
            let version = format!("{}.{}.{}", version.major, version.minor, version.patch);
            provided.push((name.clone().into_owned(), version));
        }
        if provided.len() == majors {
            return Err(missing(&contract, "v1/VERSION"));
        }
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

/// What `release/sheet.toml` says (MG-REQ-1629.6 and .8).
#[derive(Debug)]
pub(super) struct Own {
    pub(super) resources: Json,
    pub(super) fixes_advisories: Json,
    /// The keys of `project.toml` this minor version renames or removes.
    pub(super) configuration_changes: Json,
}

impl Own {
    /// Whether the key `key` of `project.toml` is listed as renamed or removed.
    pub(super) fn changes(&self, key: &str) -> bool {
        let changes = self.configuration_changes.items().iter();
        changes
            .filter_map(|change| change.get("key"))
            .any(|listed| listed.as_str() == Some(key))
    }
}

/// Reads `release/sheet.toml`, whose text is `content` (MG-REQ-1629.6 and .8).
///
/// # Errors
///
/// Fails when the file is not TOML, a key is missing or has the wrong type, or there is a
/// key the sheet does not use.
pub(super) fn sheet_toml(content: &str) -> Result<Own, Failure> {
    let wrong = |what: &str| Failure::new(format!("release/sheet.toml: {what}"));
    let table: toml::Table = content
        .parse()
        .map_err(|error: toml::de::Error| wrong(&error.to_string()))?;
    let resources = table
        .get("resources")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| wrong("has no table `resources`"))?;
    if table.len() != 3 || resources.len() != 2 {
        return Err(wrong(
            "holds only `configuration_changes`, `fixes_advisories`, `resources.memory_mib` and \
             `resources.disk_mib`",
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
    let list = |key: &str, item: fn(&toml::Value) -> Option<Json>, form: &str| {
        table
            .get(key)
            .and_then(toml::Value::as_array)
            .and_then(|items| items.iter().map(item).collect::<Option<Vec<Json>>>())
            .map(Json::Array)
            .ok_or_else(|| wrong(&format!("`{key}` is not {form}")))
    };
    Ok(Own {
        resources: object([
            ("memory_mib", size("memory_mib")?),
            ("disk_mib", size("disk_mib")?),
        ]),
        fixes_advisories: list(
            "fixes_advisories",
            |item| item.as_str().map(text),
            "a list of strings",
        )?,
        configuration_changes: list(
            "configuration_changes",
            change,
            "a list of `{ renamed = \"<key>\", to = \"<key>\" }` and `{ removed = \"<key>\" }`",
        )?,
    })
}

/// One entry of `configuration_changes` in the form of Ornis's schema; `None` when `item` is
/// neither `{ renamed, to }` nor `{ removed }`.
fn change(item: &toml::Value) -> Option<Json> {
    let entry = item.as_table()?;
    let key = |name: &str| entry.get(name)?.as_str().filter(|key| !key.is_empty());
    let (change, replacement) = match (entry.len(), key("renamed"), key("to")) {
        (2, Some(_), Some(to)) => ("renamed", text(to)),
        (1, None, None) => ("removed", Json::Null),
        _ => return None,
    };
    Some(object([
        ("key", text(key(change)?)),
        ("change", text(change)),
        ("replacement", replacement),
    ]))
}
