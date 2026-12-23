//! `mergus audit <table> --at <time> [--env <name>] [--json]`: which manifest, version,
//! quality and source loads a table had at a time, within retention (MG-REQ-1123). It changes
//! nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{Profile, Zone, zone_storage};
use mergus_catalog::{CatalogStore, ManifestAt, parse_rfc3339};
use mergus_contracts::ValidDocument;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::{Audited, OpsSettings};
use mergus_ports::Timestamp;
use mergus_project::{Configuration, closest_name, read_configuration, read_layout};
use serde_json::Value;

use crate::args::Invocation;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The positional argument: the table audited.
pub(crate) const TABLE: &str = "table";

/// The option that gives the time, RFC 3339 with an offset (MG-REQ-1123.1).
pub(crate) const AT: &str = "--at";

/// The code of a time at which the pointer named no manifest that names the table
/// (MG-REQ-1123.2).
const NO_MANIFEST: &str = "MG-1103";

/// What separates the words of a line of the human output.
const GAP: &str = "  ";

/// The instant `text` names when it is RFC 3339 with an offset, `Z` or `±HH:MM`, such as
/// `2026-11-22T10:00:00+01:00`; `None` otherwise (MG-REQ-1123.1).
pub(crate) fn instant(text: &str) -> Option<Timestamp> {
    let (local, offset_nanos) = if let Some(local) = text.strip_suffix(['Z', 'z']) {
        (local, 0)
    } else {
        let split = text.len().checked_sub(6)?;
        let (local, offset) = (text.get(..split)?, text.get(split..)?);
        let sign = match offset.as_bytes().first() {
            Some(b'+') => 1,
            Some(b'-') => -1,
            _ => return None,
        };
        let (hours, minutes) = offset.get(1..)?.split_once(':')?;
        let number = |part: &str, max: i128| {
            let digits = part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
            digits
                .then(|| part.parse::<i128>().ok())
                .flatten()
                .filter(|value| *value <= max)
        };
        let seconds = number(hours, 23)? * 3_600 + number(minutes, 59)? * 60;
        (local, sign * seconds * 1_000_000_000)
    };
    let local = local.replacen('t', "T", 1);
    let utc = parse_rfc3339(&format!("{local}Z"))?;
    Some(Timestamp::from_unix_nanos(utc.unix_nanos() - offset_nanos))
}

/// The `mergus_audit_at` document of the table and the time of `invocation` in the
/// environment `ports.env` (MG-REQ-1123.5), or the diagnostics that stop the command: the
/// project's configuration, an undeclared environment, which the caller reports
/// (MG-REQ-1206.3), and `MG-1103` when the pointer named no manifest then, or one that does
/// not name the table (MG-REQ-1123.2).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the project, the manifests, their withdrawn
/// markers or the ops tables cannot be read, and with [`CliError::Internal`] without an ops
/// database.
pub(crate) fn document(
    ports: &Ports<'_>,
    invocation: &Invocation,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CliError> {
    let environment = ports.env;
    let table = invocation.value(TABLE).unwrap_or_default();
    let given = invocation.value(AT).unwrap_or_default();
    let at = instant(given)
        .ok_or_else(|| CliError::Internal(format!("`{given}` is not a time of `{AT}`")))?;
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(Err(diagnostics));
    };
    let Ok(seen) = configuration.for_environment(environment) else {
        return Ok(Err(diagnostics));
    };
    let named = manifest_at(ports, &root, &seen, at)?;
    let Some((manifest, withdrawn)) = named else {
        let why = "its pointer named no manifest then";
        return Ok(Err(vec![no_manifest(environment, given, why)]));
    };
    let Some(entry) = manifest.tables.iter().find(|entry| entry.name == table) else {
        return Ok(Err(vec![no_table(&manifest, table, (environment, given))]));
    };
    let models = published_models(ports, &root);
    let model = models.get(table).map_or(table, String::as_str);
    let audited = Audited {
        manifest: &manifest,
        withdrawn,
        entry,
        model,
        models: &models,
    };
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let database = ports
        .ops_database
        .ok_or_else(|| CliError::Internal("no database opens `ops.duckdb`".to_owned()))?;
    mergus_ops::audit_at(database, ports.files, &settings, &audited)
        .map(Ok)
        .map_err(|error| CliError::Unreadable(error.to_string()))
}

/// The diagnostic of `table`, which is not one of `manifest`, the one `environment` had at
/// the time `given`: the closest name when there is one (MG-REQ-0359).
fn no_table(
    manifest: &MergusManifest,
    table: &str,
    (environment, given): (&str, &str),
) -> Diagnostic {
    let reason = format!(
        "the manifest `{}` it named then has no table `{table}`",
        manifest.manifest_id
    );
    let mut diagnostic = no_manifest(environment, given, &reason);
    let names = manifest.tables.iter().map(|entry| entry.name.as_str());
    if let Some(closest) = closest_name(table, names) {
        diagnostic.hint = Some(format!("Use `{closest}`."));
    }
    diagnostic
}

/// The model of each published table of the project at `root`, by the table's name; a
/// layout that cannot be read names none, and each table is then its own model.
fn published_models(ports: &Ports<'_>, root: &Path) -> BTreeMap<String, String> {
    read_layout(ports.files, root)
        .map(|layout| {
            layout
                .models
                .iter()
                .filter_map(|model| Some((model.published_name()?, model.name.clone())))
                .collect()
        })
        .unwrap_or_default()
}

/// The `MG-1103` diagnostic of `environment` at the time `given`, saying why.
fn no_manifest(environment: &str, given: &str, why: &str) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(
        NO_MANIFEST,
        format!("the environment `{environment}` at `{given}`: {why}"),
    );
    diagnostic.hint = Some(format!(
        "Give a time after the first publication of `{environment}`, and a table of the manifest it then had."
    ));
    diagnostic
}

/// The manifest the pointer of the environment of `ports` named at `at` in the gold
/// `configuration` declares, and whether it was withdrawn later; `None` when the project has
/// no gold or the pointer had not moved by then (MG-REQ-1123.2).
fn manifest_at(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
    at: Timestamp,
) -> Result<Option<(MergusManifest, bool)>, CliError> {
    let Some(gold) = zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
    else {
        return Ok(None);
    };
    if gold.profile == Profile::Cloud {
        return Err(unreadable("a `cloud` gold cannot be read by this release"));
    }
    let catalog = CatalogStore::local(ports.files, &absolute(root, &gold.location));
    let named = catalog
        .manifest_at(ports.env, at)
        .map_err(|error| unreadable(&error.to_string()))?;
    let Some(ManifestAt {
        id,
        bytes,
        withdrawn_later,
    }) = named
    else {
        return Ok(None);
    };
    let manifest: MergusManifest =
        serde_json::from_slice(&bytes).map_err(|error| unreadable(&format!("`{id}`: {error}")))?;
    Ok(Some((manifest, withdrawn_later)))
}

/// `location` resolved against `root` when it is relative.
fn absolute(root: &Path, location: &str) -> PathBuf {
    let location = Path::new(location);
    if location.is_absolute() {
        location.to_path_buf()
    } else {
        root.join(location)
    }
}

/// The error of manifests that cannot be read.
fn unreadable(reason: &str) -> CliError {
    CliError::Unreadable(format!("the manifests of the environment: {reason}"))
}

/// The human output of `document`: the manifest, the entry of the table, its tests and the
/// source loads, each `not retained` when retention removed them (MG-REQ-1123.3,
/// MG-REQ-1123.4).
pub(crate) fn lines(document: &ValidDocument) -> String {
    let value = document.value();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let entry = &value["entry"];
    let mut lines = vec![format!(
        "manifest {}{GAP}published {}",
        text(&value["manifest_id"]),
        text(&value["published_at"])
    )];
    if value["withdrawn"] == true {
        lines[0].push_str(&format!("{GAP}withdrawn later"));
    }
    let mut table = format!(
        "table {}{GAP}physical {}",
        text(&value["table"]),
        text(&entry["physical"])
    );
    if let Some(version) = entry["data_version"].as_str() {
        table.push_str(&format!("{GAP}data_version {version}"));
    }
    lines.push(table);
    lines.push(members("freshness", &entry["freshness"]));
    lines.push(members("quality", &entry["quality"]));
    lines.push(members("health", &entry["health"]));
    let retained = value["retained"] == true;
    let rows = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    if !retained {
        lines.push("tests: not retained".to_owned());
        lines.push("loads: not retained".to_owned());
    }
    for test in rows("quality") {
        lines.push(format!(
            "test {}{GAP}{}",
            text(&test["test"]),
            members("", &test).trim_start()
        ));
    }
    for load in rows("loads") {
        lines.push(format!(
            "load {}{GAP}{}",
            text(&load["table"]),
            members("", &load).trim_start()
        ));
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// `label`, then each member of `object` but `test` and `table` as `name value`, after
/// two spaces.
fn members(label: &str, object: &Value) -> String {
    let mut line = label.to_owned();
    for (name, member) in object.as_object().into_iter().flatten() {
        if name == "test" || name == "table" {
            continue;
        }
        let shown = member
            .as_str()
            .map_or_else(|| member.to_string(), str::to_owned);
        line.push_str(&format!("{GAP}{name} {shown}"));
    }
    line
}
