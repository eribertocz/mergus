//! `release-sheet`: writes the release sheet of the Ornis delivery contract C6 1.1
//! (MG-REQ-1629).
//!
//! `cargo xtask release-sheet --directory <dir> --version <version> --commit <sha>
//! --previous-schema <file>` reads the archives and SBOMs of `<dir>`, and writes
//! `mergus-<version>-release.json` next to them. `<file>` is the `project.toml` schema of the
//! previous minor version: the command fails when one of its keys is gone and
//! `release/sheet.toml` does not list it.

mod canonical;
mod keys;
mod sources;

#[cfg(test)]
mod tests;

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use sha2::{Digest as _, Sha256};

use crate::contracts::Semver;
use crate::failure::Failure;
use crate::json::Json;
use crate::workspace;
use canonical::{object, text, texts};
use sources::Own;

const REPOSITORY: &str = "https://github.com/eribertocz/mergus";
const WORKFLOW: &str = ".github/workflows/release.yml";
/// What the sheet says that no other file of the repository holds.
const SHEET: &str = "release/sheet.toml";
const PROJECT_SCHEMA: &str = "crates/mergus-project/schemas/project.schema.json";

/// The platforms of MG-REQ-1601, by their names in C6, with the extension of their archive.
const PLATFORMS: [(&str, &str); 5] = [
    ("linux-x86-64", "tar.gz"),
    ("linux-arm64", "tar.gz"),
    ("macos-x86-64", "tar.gz"),
    ("macos-arm64", "tar.gz"),
    ("windows-x86-64", "zip"),
];

/// The bindings of C6 that Mergus has no key for (MG-REQ-1629.4).
const NULL_BINDINGS: [&str; 10] = [
    "listen_address",
    "listen_port",
    "tls_certificate",
    "tls_key",
    "tls_trust_bundle",
    "issuers",
    "language",
    "public_url",
    "issuer_keys",
    "role_mapping",
];

/// The state places of MG-REQ-1550: name, role and configuration key.
const STATE: [(&str, &str, Option<&str>); 5] = [
    ("project", "durable", None),
    ("raw", "durable", Some("raw.location")),
    ("gold", "durable", Some("gold.location")),
    ("ops", "durable", Some("ops.location")),
    ("cache", "cache", Some("cache.location")),
];

/// The release the sheet describes.
struct Release<'a> {
    version: &'a str,
    commit: &'a str,
}

/// Runs `cargo xtask release-sheet`.
///
/// # Errors
///
/// Fails on wrong arguments, when a release file is missing, when a key of the previous
/// `project.toml` schema is gone, or when a source of the sheet cannot be read.
pub(crate) fn run(args: &[String]) -> Result<(), Failure> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let [
        "--directory",
        directory,
        "--version",
        version,
        "--commit",
        commit,
        "--previous-schema",
        previous,
    ] = args[..]
    else {
        return Err(Failure::new(
            "usage: cargo xtask release-sheet --directory <dir> --version <version> \
             --commit <sha> --previous-schema <file>",
        ));
    };
    let root = workspace::root()?;
    let previous = Json::parse(&workspace::read(Path::new(previous))?)?;
    let current = Json::parse(&workspace::read(&root.join(PROJECT_SCHEMA))?)?;
    let own = sources::sheet_toml(&workspace::read(&root.join(SHEET))?)?;
    check_keys(&previous, &current, &own)?;
    let directory = Path::new(directory);
    let sheet = sheet(&root, directory, &Release { version, commit }, own)?;
    let path = directory.join(format!("mergus-{version}-release.json"));
    fs::write(&path, canonical::write(&sheet)).map_err(|error| Failure::io(&path, &error))
}

/// Checks that `current` still has every key of `previous` that `own` does not list as renamed
/// or removed (MG-REQ-1629.6).
///
/// # Errors
///
/// Fails, listing the keys that are gone, or when `previous` has no key at all.
fn check_keys(previous: &Json, current: &Json, own: &Own) -> Result<(), Failure> {
    let (previous, current) = (keys::keys(previous), keys::keys(current));
    if previous.is_empty() {
        return Err(Failure::new(
            "the previous `project.toml` schema has no key",
        ));
    }
    let gone: Vec<String> = previous
        .difference(&current)
        .filter(|key| !own.changes(key))
        .map(|key| {
            format!(
                "`{key}` of `project.toml` is gone and `configuration_changes` of `{SHEET}` does \
                 not list it (MG-REQ-1629.6)"
            )
        })
        .collect();
    Failure::from_problems("release-sheet", &gone)
}

/// Builds the sheet of `release`, whose files are in `directory`.
fn sheet(root: &Path, directory: &Path, release: &Release<'_>, own: Own) -> Result<Json, Failure> {
    let events = workspace::read(&root.join("spec/contracts/events.md"))?;
    let platforms = PLATFORMS.map(|(platform, _)| platform);
    Ok(object([
        ("delivery_contract", text("1.1")),
        ("module", text("mergus")),
        ("version", text(release.version)),
        ("kind", text("tool")),
        ("source", source(release)),
        ("platforms", texts(&platforms)),
        ("files", files(directory, release.version)?),
        (
            "programs",
            Json::Array(vec![object([
                ("name", text("mergus")),
                ("role", text("main")),
            ])]),
        ),
        ("commands", commands()),
        ("configuration", configuration(release.version)),
        ("exit_codes", sources::exit_codes(&events)?),
        ("state", state()),
        ("backup", object([("method", text("stopped_copy"))])),
        (
            "upgrade",
            upgrade(release.version, own.configuration_changes)?,
        ),
        ("accepts", sources::accepts(root)?),
        ("provides", sources::provides(root)?),
        ("resources", own.resources),
        ("identity", Json::Null),
        (
            "advisories",
            text(format!("{REPOSITORY}/security/advisories")),
        ),
        ("fixes_advisories", own.fixes_advisories),
    ]))
}

fn source(release: &Release<'_>) -> Json {
    object([
        ("repository", text(REPOSITORY)),
        ("tag", text(format!("v{}", release.version))),
        ("commit", text(release.commit)),
        ("release_workflow", text(WORKFLOW)),
    ])
}

/// `files`: the archive and the SBOM of every platform, sorted by name (MG-REQ-1629.2).
fn files(directory: &Path, version: &str) -> Result<Json, Failure> {
    let mut names = Vec::new();
    for (platform, extension) in PLATFORMS {
        let stem = format!("mergus-{version}-{platform}");
        names.push((format!("{stem}.{extension}"), "archive", platform));
        names.push((format!("{stem}.cdx.json"), "bill_of_materials", platform));
    }
    names.sort();
    let mut files = Vec::new();
    for (name, role, platform) in names {
        let path = directory.join(&name);
        let bytes = fs::read(&path).map_err(|error| Failure::io(&path, &error))?;
        files.push(object([
            ("name", text(name)),
            ("role", text(role)),
            ("platform", text(platform)),
            ("sha256", text(sha256(&bytes))),
            ("size", Json::Number(bytes.len().to_string())),
        ]));
    }
    Ok(Json::Array(files))
}

/// The SHA-256 of `bytes` in lower-case hexadecimal.
fn sha256(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(bytes) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// `commands` (MG-REQ-1629.3).
fn commands() -> Json {
    let project = ["--project-file", "{configuration}", "--json"];
    let [flag, file, json] = project;
    object([
        ("version", texts(&["--version"])),
        (
            "check_configuration",
            texts(&["validate", flag, file, json]),
        ),
        (
            "verify_backup",
            texts(&["backup", "verify", "{source}", json]),
        ),
    ])
}

/// `configuration` (MG-REQ-1629.4).
fn configuration(version: &str) -> Json {
    let mut bindings = vec![
        ("tls_reload".to_owned(), text("none")),
        ("secret_reference".to_owned(), text("file_table")),
        ("generated_secrets".to_owned(), Json::Array(Vec::new())),
        ("peers".to_owned(), Json::Object(Vec::new())),
    ];
    bindings.extend(NULL_BINDINGS.map(|name| (name.to_owned(), Json::Null)));
    let reference = format!("{REPOSITORY}/blob/v{version}/{PROJECT_SCHEMA}");
    object([
        ("format", text("toml")),
        ("reference", text(reference)),
        ("schema", Json::Null),
        ("bindings", Json::Object(bindings)),
    ])
}

/// `state` (MG-REQ-1629.5, MG-REQ-1550).
fn state() -> Json {
    let place = |(name, role, key): (&str, &str, Option<&str>)| {
        object([
            ("name", text(name)),
            ("places", texts(&["directory"])),
            ("role", text(role)),
            ("configuration_key", key.map_or(Json::Null, text)),
        ])
    };
    Json::Array(STATE.into_iter().map(place).collect())
}

/// `upgrade`, with the keys `changes` (MG-REQ-1629.6). A version reads only the state of its own
/// minor version and migrates none (MG-REQ-1546.2).
///
/// # Errors
///
/// Fails when the version is not `MAJOR.MINOR.PATCH`.
fn upgrade(version: &str, changes: Json) -> Result<Json, Failure> {
    let parsed = Semver::parse(version)
        .ok_or_else(|| Failure::new(format!("`{version}` is not MAJOR.MINOR.PATCH")))?;
    let (major, minor) = (parsed.major, parsed.minor);
    let range = format!(">={major}.{minor}.0, <{major}.{}.0", minor + 1);
    Ok(object([
        ("reads_state_from", text(range)),
        ("migration", text("none")),
        ("downgrade", text("restore_only")),
        ("configuration_changes", changes),
    ]))
}
