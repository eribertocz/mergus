//! The run history the monitors of a table are judged on, read from `ops.quality` and
//! `ops.runs` (MG-REQ-0817).

use arrow::array::{Array, Int64Array};
use mergus_ports::{Database, FileSystem, SqlText, SqlValue, sql};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// The most rows of history a monitor reads (MG-REQ-0817.2, MG-REQ-0817.3).
const HISTORY: i64 = 10;

/// The non-null `measured` among the last [`HISTORY`] rows of the monitor `test` of `model`,
/// the last by the `started_at` of their run, then by `recorded_at` (MG-REQ-0817.4).
const MEASURED: SqlText = sql!(
    "SELECT measured FROM (\
 SELECT q.measured FROM quality q LEFT JOIN runs r ON r.run_id = q.run_id \
 WHERE q.model = ? AND q.test = ? AND q.kind = 'monitor' \
 ORDER BY r.started_at DESC NULLS LAST, q.recorded_at DESC LIMIT ?) AS h \
 WHERE measured IS NOT NULL"
);

/// The whole seconds from the `started_at` of the table's previous publication, the last run
/// with a manifest and a `volume` row of `model`, to the given instant (MG-REQ-0817.3).
const SINCE_PUBLICATION: SqlText = sql!(
    "SELECT CAST(floor(epoch(CAST(? AS TIMESTAMP)) - \
 epoch(r.started_at)) AS BIGINT) FROM runs r WHERE r.manifest_id IS NOT NULL AND EXISTS (\
 SELECT 1 FROM quality q WHERE q.run_id = r.run_id AND q.model = ? AND q.test = 'volume' \
 AND q.kind = 'monitor') ORDER BY r.started_at DESC LIMIT 1"
);

/// The history of the monitors of one table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorHistory {
    /// The `measured` of its last 10 `volume` rows.
    pub volume: Vec<i64>,
    /// The non-null `measured` of its last 10 `freshness` rows.
    pub freshness: Vec<i64>,
    /// The seconds from its previous publication to the start of this run; `None` without
    /// one.
    pub since_publication: Option<i64>,
}

/// The monitor history of `model` in the ops database of `settings`, for a run started at
/// `started_at` (RFC 3339), which the ops tables do not hold yet.
///
/// # Errors
///
/// Fails with the error of [`OpsStore::open`], or with [`OpsError::Database`] when a query
/// fails.
pub fn monitor_history(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    model: &str,
    started_at: &str,
) -> Result<MonitorHistory, OpsError> {
    let mut store = OpsStore::open(database, files, settings)?;
    let measured = |store: &mut OpsStore, test: &str| {
        let params = [
            SqlValue::Text(model.to_owned()),
            SqlValue::Text(test.to_owned()),
            SqlValue::Integer(HISTORY),
        ];
        integers(store, &MEASURED, &params)
    };
    let volume = measured(&mut store, "volume")?;
    let freshness = measured(&mut store, "freshness")?;
    let params = [
        SqlValue::Text(started_at.to_owned()),
        SqlValue::Text(model.to_owned()),
    ];
    let since_publication = integers(&mut store, &SINCE_PUBLICATION, &params)?
        .into_iter()
        .next();
    Ok(MonitorHistory {
        volume,
        freshness,
        since_publication,
    })
}

/// The non-null `BIGINT` values of the first column of `sql`, in order.
fn integers(
    store: &mut OpsStore,
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<Vec<i64>, OpsError> {
    let batches = store
        .connection()
        .query_arrow(sql, params)
        .map_err(|source| store.failed(source))?;
    let mut values = Vec::new();
    for batch in &batches {
        if let Some(column) = batch
            .columns()
            .first()
            .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
        {
            values.extend(
                (0..column.len())
                    .filter(|row| column.is_valid(*row))
                    .map(|row| column.value(row)),
            );
        }
    }
    Ok(values)
}
