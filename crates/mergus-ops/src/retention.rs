//! Two-tier retention: detail kept `detail_days`, the daily summary `summary_months`
//! (MG-REQ-1104.2, MG-REQ-1104.3, MG-REQ-1104.4).

use arrow::array::{Array, StringArray};
use mergus_ports::{SqlText, SqlValue, Timestamp, sql};

use crate::error::OpsError;
use crate::settings::Retention;
use crate::store::OpsStore;
use crate::tables::{ALERTS, INCIDENTS, TABLES, qualified};
use crate::time::{day, rfc3339};

/// Nanoseconds in a day.
const DAY_NANOS: i128 = 86_400_000_000_000;

/// The summary of each UTC day with runs started before the cutoff and no summary yet: one
/// row per model with steps that day, and one row `*` (MG-REQ-1104.2). The day of a step or
/// a test is the day its run started.
const SUMMARIZE: SqlText = sql!(
    "INSERT INTO daily_summary \
WITH days AS (\
 SELECT DISTINCT CAST(started_at AS DATE) AS day FROM runs \
 WHERE started_at < CAST(? AS TIMESTAMP) \
 AND CAST(started_at AS DATE) NOT IN (SELECT day FROM daily_summary)), \
run_days AS (\
 SELECT CAST(r.started_at AS DATE) AS day, r.run_id, r.exit_code, r.duration_ms FROM runs r \
 WHERE CAST(r.started_at AS DATE) IN (SELECT day FROM days)), \
step_days AS (\
 SELECT d.day, s.run_id, s.model, s.status, s.duration_ms, s.\"rows\" FROM steps s \
 JOIN run_days d ON s.run_id = d.run_id), \
test_days AS (\
 SELECT d.day, q.model, q.status FROM quality q JOIN run_days d ON q.run_id = d.run_id) \
SELECT s.day, s.model, count(DISTINCT s.run_id), count(*) FILTER (WHERE s.status = 'succeeded'), \
 coalesce(sum(s.duration_ms), 0), coalesce(sum(s.\"rows\"), 0), \
 (SELECT count(*) FROM test_days t WHERE t.day = s.day AND t.model = s.model AND t.status = 'passed'), \
 (SELECT count(*) FROM test_days t WHERE t.day = s.day AND t.model = s.model AND t.status = 'warned'), \
 (SELECT count(*) FROM test_days t WHERE t.day = s.day AND t.model = s.model AND t.status = 'failed') \
FROM step_days s GROUP BY s.day, s.model \
UNION ALL \
SELECT r.day, '*', count(*), count(*) FILTER (WHERE r.exit_code = 0), coalesce(sum(r.duration_ms), 0), \
 (SELECT coalesce(sum(s.\"rows\"), 0) FROM step_days s WHERE s.day = r.day), \
 (SELECT count(*) FROM test_days t WHERE t.day = r.day AND t.status = 'passed'), \
 (SELECT count(*) FROM test_days t WHERE t.day = r.day AND t.status = 'warned'), \
 (SELECT count(*) FROM test_days t WHERE t.day = r.day AND t.status = 'failed') \
FROM run_days r GROUP BY r.day"
);

/// The runs started before the cutoff.
const EXPIRED_RUNS: SqlText =
    sql!("SELECT run_id FROM runs WHERE started_at < CAST(? AS TIMESTAMP) ORDER BY run_id");

/// The summary rows older than `summary_months` calendar months before today.
const PRUNE_SUMMARY: SqlText = sql!(
    "DELETE FROM daily_summary \
WHERE day < CAST(? AS DATE) - to_months(CAST(? AS INTEGER))"
);

/// Applies `retention` at `now`, inside the caller's transaction, and
/// returns the runs whose detail it removed, whose log files the caller removes.
///
/// # Errors
///
/// Fails with [`OpsError::Database`] when a statement fails.
pub(crate) fn apply(
    store: &mut OpsStore,
    retention: Retention,
    now: Timestamp,
) -> Result<Vec<String>, OpsError> {
    let days = i128::from(retention.detail_days);
    let cutoff = Timestamp::from_unix_nanos(now.unix_nanos() - days * DAY_NANOS);
    let cutoff = [SqlValue::Text(rfc3339(cutoff))];
    store.execute(&SUMMARIZE, &cutoff)?;
    let expired = expired_runs(store, &cutoff)?;
    let removed =
        sql!("run_id IN (SELECT run_id FROM runs WHERE started_at < CAST(? AS TIMESTAMP))");
    for table in TABLES.iter().rev().filter(|table| table.has_run_id()) {
        let keep = if table.name == INCIDENTS.name {
            sql!(" AND state <> 'open'")
        } else if table.name == ALERTS.name {
            sql!(" AND resolved_at IS NOT NULL")
        } else {
            sql!("")
        };
        let name = qualified(table);
        let sql = sql!(
            "DELETE FROM {name} WHERE {removed}{keep}",
            name,
            removed,
            keep
        );
        store.execute(&sql, &cutoff)?;
    }
    let today = SqlValue::Text(day(now));
    let months = SqlValue::Integer(i64::from(retention.summary_months));
    store.execute(&PRUNE_SUMMARY, &[today, months])?;
    Ok(expired)
}

/// The run ids of the runs started before `cutoff`.
fn expired_runs(store: &mut OpsStore, cutoff: &[SqlValue]) -> Result<Vec<String>, OpsError> {
    let batches = store
        .connection()
        .query_arrow(&EXPIRED_RUNS, cutoff)
        .map_err(|source| store.failed(source))?;
    let mut runs = Vec::new();
    for batch in &batches {
        if let Some(column) = batch.column(0).as_any().downcast_ref::<StringArray>() {
            runs.extend(
                (0..column.len())
                    .filter(|row| column.is_valid(*row))
                    .map(|row| column.value(row).to_owned()),
            );
        }
    }
    Ok(runs)
}
