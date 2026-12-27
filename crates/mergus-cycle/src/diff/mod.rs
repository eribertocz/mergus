//! `mergus diff <from> <to>`: how the current manifests of two environments differ, in six
//! sections: models, schema, schema gate, rows, tests and cost (MG-REQ-1221). Nothing is
//! written.

mod ops;
mod rows;
mod sections;

use std::collections::BTreeMap;
use std::path::Path;

use mergus_adapter_ducklake::{Profile, Zone, ZoneStorage, resolve_location, zone_storage};
use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_diff_v1::{MergusDiff, SchemaGate, Side};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{Contract, Text, Told, ValidDocument, displayed, text, validate};
use mergus_ops::OpsSettings;
use mergus_ports::{Database, FileSystem};
use mergus_project::Configuration;
use serde_json::Value;

/// What `mergus diff` reads through.
#[derive(Clone, Copy)]
pub struct DiffPorts<'a> {
    /// The files of the project, of each gold and of the ops directory.
    pub files: &'a dyn FileSystem,
    /// The DuckDB each gold catalog is attached on to read its pinned versions.
    pub database: &'a dyn Database,
    /// The DuckDB that opens `ops.duckdb`.
    pub ops_database: &'a dyn Database,
}

/// The project `mergus diff` compares two environments of.
#[derive(Clone, Copy)]
pub struct DiffProject<'a> {
    /// The project root.
    pub root: &'a Path,
    /// Its configuration, whatever environment is selected.
    pub configuration: &'a Configuration,
    /// Its ops settings.
    pub ops: &'a OpsSettings,
    /// The model of each published table, by the table's name; a table it does not name is
    /// its own model.
    pub models: &'a BTreeMap<String, String>,
}

/// Why `mergus diff` cannot compare two environments.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DiffError {
    /// The environment has no current manifest (MG-REQ-1229).
    NeverPublished {
        /// The environment.
        environment: String,
    },
    /// A manifest, a catalog document, a pinned table or the ops tables cannot be read.
    Unreadable {
        /// The environment whose data cannot be read.
        environment: String,
        /// What failed.
        reason: Text,
    },
}

impl Told for DiffError {
    fn text(&self) -> Text {
        match self {
            Self::NeverPublished { environment } => text!("cycle-never-published", environment),
            Self::Unreadable {
                environment,
                reason,
            } => text!("cycle-unreadable", environment, reason),
        }
    }
}

displayed!(DiffError);

/// One environment compared: its current manifest and the `catalog_schema` document that
/// manifest names.
pub(crate) struct Compared {
    /// The environment.
    pub(crate) environment: String,
    /// Its gold.
    pub(crate) gold: ZoneStorage,
    /// Whether its gold is encrypted.
    pub(crate) encrypted: bool,
    /// Its current manifest.
    pub(crate) manifest: MergusManifest,
    /// The `catalog_schema` document of the manifest.
    pub(crate) schema: Value,
}

/// The `mergus_diff` document of the current manifests of `from` and `to` in `project`,
/// `from` being the older (MG-REQ-1221.1, MG-REQ-1221.8): each section is computed from the
/// two manifests, their `catalog_schema` documents, the pinned versions of the tables and the
/// ops tables of the runs that published them.
///
/// # Errors
///
/// Fails with [`DiffError::NeverPublished`] when an environment has no current manifest, and
/// with [`DiffError::Unreadable`] when an environment is not declared, its gold is `cloud`,
/// or anything it reads cannot be read.
pub fn diff(
    ports: &DiffPorts<'_>,
    project: &DiffProject<'_>,
    from: &str,
    to: &str,
) -> Result<ValidDocument, DiffError> {
    let older = compared(ports.files, project, from)?;
    let newer = compared(ports.files, project, to)?;
    let models = sections::models(&older, &newer);
    let schema = sections::schema(&older, &newer, &models);
    let rows = rows::rows(ports.database, project.root, &older, &newer)?;
    let quality = ops::OpsRuns::read(ports, project, &older, &newer)?;
    let tests = sections::tests(&models, project.models, &quality);
    let cost = sections::cost(&older, &newer, project.models, &quality);
    let document = MergusDiff {
        contract: MergusDiff::NAME.to_owned(),
        contract_version: i64::from(MergusDiff::VERSION),
        from: side(&older),
        to: side(&newer),
        models,
        schema,
        schema_gate: SchemaGate {
            from_model_hash: model_hash(&older),
            to_model_hash: model_hash(&newer),
            differs: older.manifest.model_hash != newer.manifest.model_hash,
        },
        rows,
        tests,
        cost,
    };
    validate(&document).map_err(|error| unreadable(to, error.text()))
}

/// The `model_hash` of the manifest of `compared`, empty for a project without metrics
/// (MG-REQ-0220).
fn model_hash(compared: &Compared) -> String {
    compared.manifest.model_hash.clone().unwrap_or_default()
}

/// The `from` or `to` member of `compared`.
fn side(compared: &Compared) -> Side {
    Side {
        environment: compared.environment.clone(),
        manifest_id: compared.manifest.manifest_id.clone(),
    }
}

/// The [`DiffError::Unreadable`] of `environment`.
pub(crate) fn unreadable(environment: &str, reason: Text) -> DiffError {
    DiffError::Unreadable {
        environment: environment.to_owned(),
        reason,
    }
}

/// The current manifest of `environment` and its `catalog_schema` document, through the
/// pointer `envs/<name>/latest` of its gold.
fn compared(
    files: &dyn FileSystem,
    project: &DiffProject<'_>,
    environment: &str,
) -> Result<Compared, DiffError> {
    let failed = |reason: Text| unreadable(environment, reason);
    let configuration = project
        .configuration
        .for_environment(environment)
        .map_err(|error| failed(error.text()))?;
    let never = || DiffError::NeverPublished {
        environment: environment.to_owned(),
    };
    let gold = zone_storage(&configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .ok_or_else(never)?;
    if gold.profile == Profile::Cloud {
        return Err(failed(text!("cycle-cloud-gold")));
    }
    let store = CatalogStore::local(files, &resolve_location(project.root, &gold.location));
    let current = mergus_publish::Previous::read(&store, environment)
        .map_err(|error| failed(error.text()))?
        .ok_or_else(never)?;
    let manifest = current.manifest().clone();
    let id = DocumentId {
        origin: manifest.schema_document_id.origin.clone(),
        snapshot: manifest.schema_document_id.snapshot.clone(),
    };
    let bytes = store
        .read_document(DocumentKind::Schema, &id)
        .map_err(|error| failed(error.text()))?;
    let schema = serde_json::from_slice(&bytes)
        .map_err(|error| failed(text!("cycle-schema-not-json", error)))?;
    Ok(Compared {
        environment: environment.to_owned(),
        encrypted: configuration.gold_encrypted(),
        gold,
        manifest,
        schema,
    })
}
