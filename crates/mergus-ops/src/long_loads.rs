//! The raw tables whose loads take long (MG-REQ-0469.3).

use std::collections::BTreeSet;
use std::time::Duration;

use arrow::array::AsArray as _;
use mergus_ports::{Database, FileSystem, SqlText, SqlValue, sql};

use crate::error::OpsError;
use crate::freshness::RawTable;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// The raw tables whose last succeeded load in an environment took at least some seconds.
const LONG: SqlText = sql!(
    "SELECT l.source, l.table_name FROM loads l JOIN runs r ON r.run_id = l.run_id \
 WHERE r.environment = ? AND l.status = 'succeeded' AND l.finished_at IS NOT NULL \
 GROUP BY l.source, l.table_name \
 HAVING arg_max(epoch(l.finished_at) - epoch(l.started_at), l.started_at) >= ?"
);

/// The raw tables whose last succeeded load in `environment` took `least` or more, in operations of
/// `settings`; none without an ops database, which is then not created.
///
/// # Errors
///
/// Fails with the error of [`OpsStore::read`], or with [`OpsError::Database`] when the query fails.
pub fn long_loads(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    (environment, least): (&str, Duration),
) -> Result<BTreeSet<RawTable>, OpsError> {
    let Some(mut store) = OpsStore::read(database, files, settings)? else {
        return Ok(BTreeSet::new());
    };
    let least = i64::try_from(least.as_secs()).unwrap_or(i64::MAX);
    let params = [
        SqlValue::Text(environment.to_owned()),
        SqlValue::Integer(least),
    ];
    let mut long = BTreeSet::new();
    for batch in store.query(&LONG, &params)? {
        let text = |index: usize| batch.column(index).as_string_opt::<i32>();
        if let (Some(sources), Some(tables)) = (text(0), text(1)) {
            let rows = (0..batch.num_rows()).map(|row| (sources.value(row), tables.value(row)));
            long.extend(rows.map(|(source, table)| (source.to_owned(), table.to_owned())));
        }
    }
    Ok(long)
}
