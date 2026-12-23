//! What `mergus why` reads of the ops tables (MG-REQ-0740.1, MG-REQ-0740.2): the newest run
//! of an environment, its steps, the newest earlier run that computed a model with its steps,
//! and the raw tables loaded between the two.

use std::collections::{BTreeMap, BTreeSet};

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_ports::{Database, FileSystem, SqlText, SqlValue, Timestamp, sql};

use crate::error::OpsError;
use crate::freshness::RawTable;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// The newest `run` or `backfill` of an environment, in microseconds since the epoch.
const NEWEST: SqlText = sql!(
    "SELECT run_id, command, status, \
 CAST(epoch_us(started_at) AS BIGINT) FROM runs \
 WHERE environment = ? AND command IN ('run', 'backfill') \
 ORDER BY started_at DESC, run_id DESC LIMIT 1"
);

/// The steps of a run, oldest first.
const STEPS: SqlText = sql!(
    "SELECT model, step_id, status FROM steps WHERE run_id = ? \
 ORDER BY started_at, step_id"
);

/// The newest run of an environment, other than a run and started before it, that computed
/// a model with success.
const EARLIER: SqlText = sql!(
    "SELECT r.run_id FROM runs r \
 JOIN steps s ON s.run_id = r.run_id \
 WHERE r.environment = ? AND r.run_id <> ? AND s.model = ? AND s.status = 'succeeded' \
 AND r.started_at < (SELECT started_at FROM runs WHERE run_id = ?) \
 ORDER BY r.started_at DESC, r.run_id DESC LIMIT 1"
);

/// The raw tables with a succeeded load of more than 0 rows, by a run of an environment, that
/// finished after one run started and before another started.
const LOADED: SqlText = sql!(
    "SELECT DISTINCT l.source, l.table_name FROM loads l \
 JOIN runs r ON r.run_id = l.run_id \
 WHERE r.environment = ? AND l.status = 'succeeded' AND l.rows > 0 \
 AND l.finished_at > (SELECT started_at FROM runs WHERE run_id = ?) \
 AND l.finished_at < (SELECT started_at FROM runs WHERE run_id = ?)"
);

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
    /// The newest earlier run of the environment that computed the model asked about, with
    /// the `step_id` of each of its steps; `None` when there is none.
    pub earlier: Option<EarlierRun>,
    /// The raw tables, as source and table, with a succeeded load of more than 0 rows that
    /// finished after the earlier run started and before this one started.
    pub loaded: BTreeSet<RawTable>,
}

/// The newest earlier run that computed a model (MG-REQ-0740.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlierRun {
    /// Its `run_id`.
    pub run_id: String,
    /// The `step_id` of each of its steps, by model.
    pub steps: BTreeMap<String, String>,
}

/// The newest run of `environment` in the ops database of `settings`, with the newest earlier
/// run that computed `model` and the raw tables loaded between them; `None` without an ops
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
    model: &str,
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
    let found = query(&mut store, &NEWEST, &[text(environment)])?;
    let Some(mut run) = found.iter().find_map(newest) else {
        return Ok(None);
    };
    for batch in query(&mut store, &STEPS, &[text(&run.run_id)])? {
        for (model, step_id, status) in rows3(&batch) {
            run.steps.insert(model, RunStep { step_id, status });
        }
    }
    let params = [
        text(environment),
        text(&run.run_id),
        text(model),
        text(&run.run_id),
    ];
    let earlier = query(&mut store, &EARLIER, &params)?
        .iter()
        .find_map(|batch| rows1(batch).into_iter().next());
    if let Some(earlier_id) = earlier {
        earlier_facts(&mut store, (environment, &mut run), earlier_id)?;
    }
    Ok(Some(run))
}

/// Fills `run` with the run `earlier_id`, the newest earlier run that computed the model,
/// with its steps, and the raw tables loaded with rows by runs of `environment` since it
/// started.
fn earlier_facts(
    store: &mut OpsStore,
    (environment, run): (&str, &mut NewestRun),
    earlier_id: String,
) -> Result<(), OpsError> {
    let text = |value: &str| SqlValue::Text(value.to_owned());
    let mut steps = BTreeMap::new();
    for batch in query(store, &STEPS, &[text(&earlier_id)])? {
        for (model, step_id, _) in rows3(&batch) {
            steps.insert(model, step_id);
        }
    }
    let params = [text(environment), text(&earlier_id), text(&run.run_id)];
    for batch in query(store, &LOADED, &params)? {
        run.loaded.extend(rows2(&batch));
    }
    run.earlier = Some(EarlierRun {
        run_id: earlier_id,
        steps,
    });
    Ok(())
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
        earlier: None,
        loaded: BTreeSet::new(),
    })
}

fn rows1(batch: &RecordBatch) -> Vec<String> {
    let Some(first) = strings(batch, 0) else {
        return Vec::new();
    };
    (0..batch.num_rows())
        .filter(|row| first.is_valid(*row))
        .map(|row| first.value(row).to_owned())
        .collect()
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
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<Vec<RecordBatch>, OpsError> {
    store
        .connection()
        .query_arrow(sql, params)
        .map_err(|source| store.failed(source))
}
