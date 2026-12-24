//! What the age of a gold table is computed from (MG-REQ-0731.1, MG-REQ-0731.2): when each raw
//! table was last checked by a run of an environment, and how long a run of it usually takes.

use std::collections::BTreeMap;
use std::time::Duration;

use arrow::array::{Array, Int64Array, StringArray};
use mergus_ports::{Database, FileSystem, SqlText, SqlValue, Timestamp, sql};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// The newest `started_at` of the `succeeded` loads of each raw table made by a run of an
/// environment, whether or not they brought rows, in microseconds since the epoch.
const LAST_CHECKED: SqlText = sql!(
    "SELECT l.source, l.table_name, \
 CAST(epoch_us(max(l.started_at)) AS BIGINT) FROM loads l JOIN runs r ON r.run_id = l.run_id \
 WHERE r.environment = ? AND l.status = 'succeeded' GROUP BY l.source, l.table_name"
);

/// The median `duration_ms` of the last 10 succeeded `run` rows of an environment, and how
/// many there are.
const EXPECTED: SqlText = sql!(
    "SELECT CAST(round(median(duration_ms)) AS BIGINT), count(*) FROM (\
 SELECT duration_ms FROM runs WHERE environment = ? AND command = 'run' \
 AND status = 'succeeded' AND duration_ms IS NOT NULL ORDER BY started_at DESC LIMIT 10) AS h"
);

/// The fewest runs whose median is the expected duration (MG-REQ-0731.2).
const FEWEST_RUNS: i64 = 3;

/// A raw table: its source and its declared table.
pub type RawTable = (String, String);

/// What the age of the gold tables of an environment is computed from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FreshnessFacts {
    /// When each raw table was last checked by a run of the environment.
    pub last_checked: BTreeMap<RawTable, Timestamp>,
    /// The median duration of its last 10 succeeded runs, when there are at least 3.
    pub expected: Option<Duration>,
}

/// The facts of `environment` in the ops database of `settings`; none without an ops
/// database, which is then not created.
///
/// # Errors
///
/// Fails with the error of [`OpsStore::open`], or with [`OpsError::Database`] when a query
/// fails.
pub fn freshness_facts(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    environment: &str,
) -> Result<FreshnessFacts, OpsError> {
    let path = settings.database();
    let exists = files.exists(&path).map_err(|source| OpsError::File {
        path: path.display().to_string(),
        source,
    })?;
    if !exists {
        return Ok(FreshnessFacts::default());
    }
    let mut store = OpsStore::open(database, files, settings)?;
    let params = [SqlValue::Text(environment.to_owned())];
    let last_checked = last_checked(&query(&mut store, &LAST_CHECKED, &params)?);
    let expected = expected(&query(&mut store, &EXPECTED, &params)?);
    Ok(FreshnessFacts {
        last_checked,
        expected,
    })
}

/// The newest check of each raw table, from the batches of [`LAST_CHECKED`].
fn last_checked(batches: &[arrow::array::RecordBatch]) -> BTreeMap<RawTable, Timestamp> {
    let mut last_checked = BTreeMap::new();
    for batch in batches {
        let text = |index: usize| {
            batch
                .columns()
                .get(index)
                .and_then(|column| column.as_any().downcast_ref::<StringArray>())
        };
        let micros = batch
            .columns()
            .get(2)
            .and_then(|column| column.as_any().downcast_ref::<Int64Array>());
        if let (Some(sources), Some(tables), Some(micros)) = (text(0), text(1), micros) {
            for row in (0..batch.num_rows()).filter(|row| micros.is_valid(*row)) {
                let at = Timestamp::from_unix_nanos(i128::from(micros.value(row)) * 1_000);
                let key = (sources.value(row).to_owned(), tables.value(row).to_owned());
                last_checked.insert(key, at);
            }
        }
    }
    last_checked
}

/// The expected duration of a run, from the batches of [`EXPECTED`]: the median of the last
/// runs when there are at least [`FEWEST_RUNS`].
fn expected(batches: &[arrow::array::RecordBatch]) -> Option<Duration> {
    batches.iter().find_map(|batch| {
        let column = |index: usize| {
            batch
                .columns()
                .get(index)
                .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
        };
        let (median, count) = (column(0)?, column(1)?);
        (batch.num_rows() > 0 && count.value(0) >= FEWEST_RUNS && median.is_valid(0))
            .then(|| {
                u64::try_from(median.value(0))
                    .ok()
                    .map(Duration::from_millis)
            })
            .flatten()
    })
}

fn query(
    store: &mut OpsStore,
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<Vec<arrow::array::RecordBatch>, OpsError> {
    store
        .connection()
        .query_arrow(sql, params)
        .map_err(|source| store.failed(source))
}
