//! `mergus audit <table> --at <time>`: what a table had in the manifest the pointer of its
//! environment named at a time, with the quality and the source loads of that manifest's
//! run, as long as retention kept them (MG-REQ-1123). Nothing is written.

use std::collections::BTreeMap;

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_contracts::generated::mergus_audit_at_v1::{Entry, Load, MergusAuditAt, Test};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_contracts::{Contract, Text, ValidDocument, text, validate};
use mergus_ports::{Database, FileSystem, SqlText, SqlValue, sql};
use serde_json::Value;

use crate::error::OpsError;
use crate::lineage::{existing, raw_upstream};
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// Whether the ops tables still hold a run (MG-REQ-1123.4).
const RETAINED: SqlText = sql!("SELECT count(*) FROM runs WHERE run_id = ?");

/// The `ops.quality` rows of a run for a model (MG-REQ-1123.3).
const QUALITY: SqlText = sql!(
    "SELECT test, kind, status, failing_rows, measured, \
 strftime(recorded_at, '%Y-%m-%dT%H:%M:%S.%gZ') FROM quality \
 WHERE run_id = ? AND model = ? ORDER BY test, recorded_at, kind, status"
);

/// The members of a manifest entry the output holds (MG-REQ-1123.3).
const ENTRY: [&str; 5] = ["physical", "data_version", "freshness", "quality", "health"];

/// What `mergus audit --at` reports: the manifest the pointer named at the time, whether it
/// was withdrawn later, and the entry of the table in it.
#[derive(Clone, Copy, Debug)]
pub struct Audited<'a> {
    /// The manifest the pointer named at the time (MG-REQ-1123.2).
    pub manifest: &'a MergusManifest,
    /// Whether that manifest was withdrawn later (MG-REQ-0256).
    pub withdrawn: bool,
    /// The entry of the table in that manifest.
    pub entry: &'a Table,
    /// The model of the table.
    pub model: &'a str,
    /// The model of each table, by its name; a table it does not name is its own model.
    pub models: &'a BTreeMap<String, String>,
}

/// The `mergus_audit_at` document of `audited`, against the ops tables of `settings`
/// (MG-REQ-1123.3 to MG-REQ-1123.5). Without an ops database, which is then not created, or
/// without the `ops.runs` row of the manifest's run, nothing was retained and `quality` and
/// `loads` are empty.
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the ops directory cannot be read, with
/// [`OpsError::Database`] when the ops database cannot be opened or queried, and with
/// [`OpsError::Journal`] when the document does not match its contract.
pub fn audit_at(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    audited: &Audited<'_>,
) -> Result<ValidDocument, OpsError> {
    let path = settings.database();
    let invalid = |reason: Text| OpsError::Journal {
        path: path.display().to_string(),
        line: 0,
        reason,
    };
    let manifest = audited.manifest;
    let mut store = existing(database, files, settings)?;
    let mut retained = false;
    let (mut quality, mut loads) = (Vec::new(), Vec::new());
    if let Some(store) = store.as_mut()
        && is_retained(store, &manifest.run_id)?
    {
        retained = true;
        quality = tests(store, &manifest.run_id, audited.model)?;
        loads = raw_upstream(store, manifest, audited.models, audited.model)?
            .into_iter()
            .map(|node| {
                let version = node.version;
                Load {
                    table: node.name,
                    run_id: version.as_ref().and_then(|v| v.run_id.clone()),
                    finished_at: version.as_ref().and_then(|v| v.finished_at.clone()),
                    rows: version.as_ref().and_then(|v| v.rows),
                }
            })
            .collect();
    }
    let entry = audited.entry;
    let document = MergusAuditAt {
        contract: MergusAuditAt::NAME.to_owned(),
        contract_version: i64::from(MergusAuditAt::VERSION),
        environment: manifest.environment.clone(),
        table: entry.name.clone(),
        manifest_id: manifest.manifest_id.clone(),
        published_at: manifest.published_at.clone(),
        withdrawn: audited.withdrawn,
        entry: audited_entry(entry).map_err(invalid)?,
        retained,
        quality,
        loads,
    };
    validate(&document).map_err(|error| invalid(Text::verbatim(error.to_string())))
}

/// The members of `entry` that MG-REQ-1123.3 names, as the `entry` of `mergus_audit_at`.
fn audited_entry(entry: &Table) -> Result<Entry, Text> {
    let failed = |error: serde_json::Error| Text::verbatim(error.to_string());
    let Value::Object(mut members) = serde_json::to_value(entry).map_err(failed)? else {
        return Err(text!("ops-entry-not-an-object"));
    };
    members.retain(|name, _| ENTRY.contains(&name.as_str()));
    serde_json::from_value(Value::Object(members)).map_err(failed)
}

/// Whether `ops.runs` holds the run `run_id`.
fn is_retained(store: &mut OpsStore, run_id: &str) -> Result<bool, OpsError> {
    let params = [SqlValue::Text(run_id.to_owned())];
    let batches = store
        .connection()
        .query_arrow(&RETAINED, &params)
        .map_err(|source| store.failed(source))?;
    Ok(batches.iter().any(|batch| {
        integer(batch, 0)
            .is_some_and(|counts| batch.num_rows() > 0 && counts.is_valid(0) && counts.value(0) > 0)
    }))
}

/// The `ops.quality` rows of the run `run_id` for `model`.
fn tests(store: &mut OpsStore, run_id: &str, model: &str) -> Result<Vec<Test>, OpsError> {
    let params = [
        SqlValue::Text(run_id.to_owned()),
        SqlValue::Text(model.to_owned()),
    ];
    let batches = store
        .connection()
        .query_arrow(&QUALITY, &params)
        .map_err(|source| store.failed(source))?;
    let mut rows = Vec::new();
    for batch in &batches {
        let (Some(test), Some(kind), Some(status), Some(recorded)) = (
            text(batch, 0),
            text(batch, 1),
            text(batch, 2),
            text(batch, 5),
        ) else {
            continue;
        };
        let (failing, measured) = (integer(batch, 3), integer(batch, 4));
        let number = |column: Option<&Int64Array>, row: usize| {
            column.and_then(|column| column.is_valid(row).then(|| column.value(row)))
        };
        for row in 0..batch.num_rows() {
            rows.push(Test {
                test: test.value(row).to_owned(),
                kind: kind.value(row).to_owned(),
                status: status.value(row).to_owned(),
                failing_rows: number(failing, row),
                measured: number(measured, row),
                recorded_at: recorded.value(row).to_owned(),
            });
        }
    }
    Ok(rows)
}

/// The text column `index` of `batch`.
fn text(batch: &RecordBatch, index: usize) -> Option<&StringArray> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<StringArray>())
}

/// The integer column `index` of `batch`.
fn integer(batch: &RecordBatch, index: usize) -> Option<&Int64Array> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
}
