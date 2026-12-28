//! `mergus status`: the state of every table of the current manifest of an environment,
//! combining its last run, its freshness and its quality (MG-REQ-1121.1, MG-REQ-1121.2,
//! MG-REQ-1121.4). Nothing is written.

use std::collections::BTreeMap;

use arrow::array::{Array, StringArray};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::generated::mergus_status_v1::{MergusStatus, Table, TableState};
use mergus_contracts::{Contract, Told, ValidDocument, text, validate};
use mergus_ports::{Database, FileSystem, PortError, SqlText, SqlValue, Timestamp, sql};
use serde_json::Value;

use crate::error::OpsError;
use crate::health::quality_reason;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use crate::time::rfc3339;

/// The newest `ops.steps` row of each model among the runs of an environment that started
/// after a run, when its status is `failed`: its model and its run (MG-REQ-1121.2). A run
/// the ops tables no longer hold is replaced by the given instant.
const FAILED_STEPS: SqlText = sql!(
    "SELECT model, run_id FROM (\
 SELECT s.model, s.run_id, s.status, row_number() OVER (PARTITION BY s.model \
 ORDER BY s.started_at DESC, r.started_at DESC, s.run_id DESC) AS newest \
 FROM steps s JOIN runs r ON r.run_id = s.run_id \
 WHERE r.environment = ? AND r.started_at > coalesce(\
 (SELECT started_at FROM runs WHERE run_id = ?), CAST(? AS TIMESTAMP))) AS h \
 WHERE newest = 1 AND status = 'failed'"
);

/// What `mergus status` checks: the current manifest of an environment, the model of each of
/// its tables, the tables older than their freshness target, and when.
#[derive(Clone, Copy, Debug)]
pub struct Checked<'a> {
    /// The current manifest of the environment.
    pub manifest: &'a MergusManifest,
    /// The model of each table, by its name; a table it does not name is its own model.
    pub models: &'a BTreeMap<String, String>,
    /// The reason of each table in breach at `now`, by name, judged by the caller
    /// (MG-REQ-1121.2, MG-REQ-0732.1).
    pub breaches: &'a BTreeMap<String, String>,
    /// When the health is computed.
    pub now: Timestamp,
}

/// The `mergus_status` document of `checked`, against the ops tables of `settings`
/// (MG-REQ-1121.4). Every table of the manifest is listed, sorted by name. Without an ops
/// database, no run failed.
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the ops directory or a run report cannot be read, with
/// [`OpsError::Database`] when the ops database cannot be opened or queried, and with
/// [`OpsError::Journal`] when the document does not match its contract.
pub fn status(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    checked: &Checked<'_>,
) -> Result<ValidDocument, OpsError> {
    let manifest = checked.manifest;
    let failed = failed_runs(database, files, settings, manifest)?;
    let mut tables = Vec::with_capacity(manifest.tables.len());
    for entry in &manifest.tables {
        let model = checked.models.get(&entry.name).unwrap_or(&entry.name);
        let last_run = match failed.get(model) {
            Some(run_id) => Some(failure(files, settings, run_id)?),
            None => None,
        };
        let freshness = checked.breaches.get(&entry.name).cloned();
        let quality = quality_reason(entry);
        let state = if last_run.is_some() {
            TableState::Failing
        } else if freshness.is_some() || quality.is_some() {
            TableState::Warning
        } else {
            TableState::Healthy
        };
        tables.push(Table {
            name: entry.name.clone(),
            state,
            reasons: last_run
                .into_iter()
                .chain(freshness)
                .chain(quality)
                .collect(),
        });
    }
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    let document = MergusStatus {
        contract: MergusStatus::NAME.to_owned(),
        contract_version: i64::from(MergusStatus::VERSION),
        environment: manifest.environment.clone(),
        manifest_id: manifest.manifest_id.clone(),
        checked_at: rfc3339(checked.now),
        tables,
    };
    validate(&document).map_err(|error| OpsError::Journal {
        path: settings.database().display().to_string(),
        line: 0,
        reason: error.text(),
    })
}

/// The run whose step of each model failed last after the run of `manifest`, by model; empty
/// when there is no ops database, which is then not created.
fn failed_runs(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    manifest: &MergusManifest,
) -> Result<BTreeMap<String, String>, OpsError> {
    let path = settings.database();
    let exists = files.exists(&path).map_err(|source| OpsError::File {
        path: path.display().to_string(),
        source,
    })?;
    if !exists {
        return Ok(BTreeMap::new());
    }
    let mut store = OpsStore::open(database, files, settings)?;
    let params = [
        SqlValue::Text(manifest.environment.clone()),
        SqlValue::Text(manifest.run_id.clone()),
        SqlValue::Text(manifest.published_at.clone()),
    ];
    let batches = store
        .connection()
        .query_arrow(&FAILED_STEPS, &params)
        .map_err(|source| store.failed(source))?;
    let mut failed = BTreeMap::new();
    for batch in &batches {
        let text = |index: usize| {
            batch
                .columns()
                .get(index)
                .and_then(|column| column.as_any().downcast_ref::<StringArray>())
        };
        if let (Some(models), Some(runs)) = (text(0), text(1)) {
            for row in (0..batch.num_rows()).filter(|row| models.is_valid(*row)) {
                failed.insert(models.value(row).to_owned(), runs.value(row).to_owned());
            }
        }
    }
    Ok(failed)
}

/// `last run <run_id> failed: <code>`, with the `error_code` of the run's report; without
/// `: <code>` when the report names none (MG-REQ-1121.2).
fn failure(
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
) -> Result<String, OpsError> {
    let path = settings.report(run_id);
    let code = match files.read(&path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|report| report["error_code"].as_str().map(str::to_owned)),
        Err(PortError::NotFound(_)) => None,
        Err(source) => {
            return Err(OpsError::File {
                path: path.display().to_string(),
                source,
            });
        }
    };
    let reason = match code {
        Some(code) => text!("ops-last-run-failed-with", run_id, code),
        None => text!("ops-last-run-failed", run_id),
    };
    Ok(reason.to_string())
}
