//! What `mergus why` reads of the ops tables (MG-REQ-0740.2): the newest run of an
//! environment, the steps of that run, and the fingerprint each model had in the runs before
//! it.

use std::collections::BTreeMap;

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_ports::{Database, FileSystem, SqlValue, Timestamp};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// The newest `run` or `backfill` of an environment, in microseconds since the epoch.
const NEWEST: &str = "SELECT run_id, command, status, \
 CAST(epoch_us(started_at) AS BIGINT) FROM runs \
 WHERE environment = ? AND command IN ('run', 'backfill') \
 ORDER BY started_at DESC, run_id DESC LIMIT 1";

/// The steps of a run, oldest first.
const STEPS: &str = "SELECT model, step_id, status FROM steps WHERE run_id = ? \
 ORDER BY started_at, step_id";

/// The succeeded steps of the runs of an environment that started before a run, newest
/// first.
const EARLIER: &str = "SELECT s.model, s.step_id FROM steps s JOIN runs r ON r.run_id = s.run_id \
 WHERE r.environment = ? AND s.status = 'succeeded' AND r.run_id <> ? \
 AND r.started_at <= (SELECT started_at FROM runs WHERE run_id = ?) \
 ORDER BY r.started_at DESC, s.started_at DESC";

/// One step of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunStep {
    /// Its `step_id`: the step's fingerprint.
    pub step_id: String,
    /// How it ended.
    pub status: String,
}

/// The newest run of an environment, as `ops.runs` and `ops.steps` hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewestRun {
    /// Its `run_id`.
    pub run_id: String,
    /// `run` or `backfill`.
    pub command: String,
    /// How it ended.
    pub status: String,
    /// When it started.
    pub started_at: Timestamp,
    /// Its steps, by model; the last one of a model when it has several.
    pub steps: BTreeMap<String, RunStep>,
    /// The `step_id` of the newest succeeded step of each model in the runs of the
    /// environment before it.
    pub earlier: BTreeMap<String, String>,
}

/// The newest run of `environment` in the ops database of `settings`; `None` without an ops
/// database, which is then not created, or without a run.
///
/// # Errors
///
/// Fails with the error of [`OpsStore::open`], or with [`OpsError::Database`] when a query
/// fails.
pub fn newest_run(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    environment: &str,
) -> Result<Option<NewestRun>, OpsError> {
    let path = settings.database();
    let exists = files.exists(&path).map_err(|source| OpsError::File {
        path: path.display().to_string(),
        source,
    })?;
    if !exists {
        return Ok(None);
    }
    let mut store = OpsStore::open(database, files, settings)?;
    let text = |value: &str| SqlValue::Text(value.to_owned());
    let found = query(&mut store, NEWEST, &[text(environment)])?;
    let Some(mut run) = found.iter().find_map(newest) else {
        return Ok(None);
    };
    for batch in query(&mut store, STEPS, &[text(&run.run_id)])? {
        for (model, step_id, status) in rows3(&batch) {
            run.steps.insert(model, RunStep { step_id, status });
        }
    }
    let params = [text(environment), text(&run.run_id), text(&run.run_id)];
    for batch in query(&mut store, EARLIER, &params)? {
        for (model, step_id) in rows2(&batch) {
            run.earlier.entry(model).or_insert(step_id);
        }
    }
    Ok(Some(run))
}

fn strings(batch: &RecordBatch, index: usize) -> Option<&StringArray> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<StringArray>())
}

fn newest(batch: &RecordBatch) -> Option<NewestRun> {
    let micros = batch
        .columns()
        .get(3)
        .and_then(|column| column.as_any().downcast_ref::<Int64Array>())?;
    let (ids, commands, statuses) = (strings(batch, 0)?, strings(batch, 1)?, strings(batch, 2)?);
    (batch.num_rows() > 0 && micros.is_valid(0)).then(|| NewestRun {
        run_id: ids.value(0).to_owned(),
        command: commands.value(0).to_owned(),
        status: statuses.value(0).to_owned(),
        started_at: Timestamp::from_unix_nanos(i128::from(micros.value(0)) * 1_000),
        steps: BTreeMap::new(),
        earlier: BTreeMap::new(),
    })
}

fn rows2(batch: &RecordBatch) -> Vec<(String, String)> {
    let (Some(first), Some(second)) = (strings(batch, 0), strings(batch, 1)) else {
        return Vec::new();
    };
    (0..batch.num_rows())
        .filter(|row| first.is_valid(*row) && second.is_valid(*row))
        .map(|row| (first.value(row).to_owned(), second.value(row).to_owned()))
        .collect()
}

fn rows3(batch: &RecordBatch) -> Vec<(String, String, String)> {
    let (Some(first), Some(second), Some(third)) =
        (strings(batch, 0), strings(batch, 1), strings(batch, 2))
    else {
        return Vec::new();
    };
    (0..batch.num_rows())
        .filter(|row| {
            [first, second, third]
                .iter()
                .all(|column| column.is_valid(*row))
        })
        .map(|row| {
            (
                first.value(row).to_owned(),
                second.value(row).to_owned(),
                third.value(row).to_owned(),
            )
        })
        .collect()
}

fn query(
    store: &mut OpsStore,
    sql: &str,
    params: &[SqlValue],
) -> Result<Vec<RecordBatch>, OpsError> {
    store
        .connection()
        .query_arrow(sql, params)
        .map_err(|source| store.failed(source))
}
