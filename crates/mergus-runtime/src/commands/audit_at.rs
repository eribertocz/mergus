//! `mergus audit <table> --at <time> [--env <name>] [--json]`: which manifest, version,
//! quality and source loads a table had at a time, within retention (MG-REQ-1123). It changes
//! nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{Profile, Zone, zone_storage};
use mergus_catalog::{CatalogStore, ManifestAt};
use mergus_command::values::instant;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::{Audited, OpsSettings};
use mergus_ports::Timestamp;
use mergus_project::{Configuration, closest_name, read_configuration, read_layout};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{AT, TABLE};
use crate::commands::validate::collect;
use mergus_contracts::{Diagnostic, Text, Told, ValidDocument, text};

/// The code of a time at which the pointer named no manifest that names the table
/// (MG-REQ-1123.2).
const NO_MANIFEST: &str = "MG-1103";

/// The `mergus_audit_at` document of the table and the time of `invocation` in the
/// environment `ports.env` (MG-REQ-1123.5), or the diagnostics that stop the command: the
/// project's configuration, an undeclared environment, which the caller reports
/// (MG-REQ-1206.3), and `MG-1103` when the pointer named no manifest then, or one that does
/// not name the table (MG-REQ-1123.2).
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the project, the manifests, their withdrawn
/// markers or the ops tables cannot be read, and with [`CommandError::Internal`] without an ops
/// database.
pub(crate) fn document(
    ports: &Ports<'_>,
    invocation: &Invocation,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CommandError> {
    let environment = ports.env;
    let table = invocation.value(TABLE).unwrap_or_default();
    let given = invocation.value(AT).unwrap_or_default();
    let at = instant(given)
        .map(Timestamp::from_unix_nanos)
        .ok_or_else(|| CommandError::Internal(text!("runtime-not-a-time", given, option = AT)))?;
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
        let why = text!("runtime-no-pointer-then");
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
        .ops_waiting()
        .ok_or_else(|| CommandError::Internal(text!("runtime-no-ops-database")))?;
    mergus_ops::audit_at(&database, ports.files, &settings, &audited)
        .map(Ok)
        .map_err(|error| CommandError::Unreadable(error.text()))
}

/// The diagnostic of `table`, which is not one of `manifest`, the one `environment` had at
/// the time `given`: the closest name when there is one (MG-REQ-0359).
fn no_table(
    manifest: &MergusManifest,
    table: &str,
    (environment, given): (&str, &str),
) -> Diagnostic {
    let reason = text!(
        "runtime-no-table-then",
        manifest = &manifest.manifest_id,
        table
    );
    let mut diagnostic = no_manifest(environment, given, reason);
    let names = manifest.tables.iter().map(|entry| entry.name.as_str());
    if let Some(closest) = closest_name(table, names) {
        diagnostic.hint = Some(text!("runtime-use", name = closest));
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
fn no_manifest(environment: &str, given: &str, why: Text) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(
        NO_MANIFEST,
        text!("runtime-environment-at", environment, given, why),
    );
    diagnostic.hint = Some(text!("runtime-hint-later", environment));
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
) -> Result<Option<(MergusManifest, bool)>, CommandError> {
    let Some(gold) = zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
    else {
        return Ok(None);
    };
    if gold.profile == Profile::Cloud {
        return Err(unreadable(text!("runtime-cloud-gold")));
    }
    let catalog = CatalogStore::local(ports.files, &absolute(root, &gold.location));
    let named = catalog
        .manifest_at(ports.env, at)
        .map_err(|error| unreadable(error.text()))?;
    let Some(ManifestAt {
        id,
        bytes,
        withdrawn_later,
    }) = named
    else {
        return Ok(None);
    };
    let manifest: MergusManifest = serde_json::from_slice(&bytes)
        .map_err(|error| unreadable(text!("runtime-of", name = id.as_str(), error)))?;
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
fn unreadable(reason: Text) -> CommandError {
    CommandError::Unreadable(text!("runtime-manifests", reason))
}
