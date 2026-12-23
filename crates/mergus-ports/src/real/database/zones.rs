//! Time zones (MG-REQ-0605): every connection has the zone UTC, whatever the host's, with the
//! `icu` extension compiled in; and the values of a zoned column reach a table exactly.

use std::sync::Arc;

use arrow::array::make_array;
use arrow::datatypes::{DataType, Schema, TimeUnit};
use arrow::record_batch::RecordBatch;
use duckdb::Connection;

use super::failed;
use crate::{PortError, SqlText, quote_identifier, sql};

#[cfg(test)]
mod tests;

/// Gives every session of the database of `connection` the zone UTC and the Gregorian
/// calendar. `icu` starts with the host's. A locked session can change neither.
///
/// # Errors
///
/// Fails when DuckDB refuses the setting.
pub(super) fn in_utc(connection: &Connection) -> Result<(), PortError> {
    connection
        .execute_batch(
            sql!("SET GLOBAL TimeZone = 'UTC'; SET GLOBAL Calendar = 'gregorian'").as_str(),
        )
        .map_err(failed)
}

/// `batch` with its instants in nanoseconds without their zone, the same ones in UTC, the zone
/// DuckDB reads them in; `None` when it has none. The appender would round them to
/// microseconds: [`append`] does not.
///
/// # Errors
///
/// Fails when Arrow refuses a column without its zone, which is an error of Mergus.
pub(super) fn exact(batch: &RecordBatch) -> Result<Option<Naive>, String> {
    let naive = DataType::Timestamp(TimeUnit::Nanosecond, None);
    let schema = batch.schema();
    let mut names = Vec::new();
    let mut fields = Vec::with_capacity(batch.num_columns());
    let mut columns = Vec::with_capacity(batch.num_columns());
    for (field, column) in schema.fields().iter().zip(batch.columns()) {
        let zoned = matches!(
            field.data_type(),
            DataType::Timestamp(TimeUnit::Nanosecond, Some(_))
        );
        if !zoned {
            fields.push(field.as_ref().clone());
            columns.push(Arc::clone(column));
            continue;
        }
        let data = column.to_data().into_builder().data_type(naive.clone());
        columns.push(make_array(data.build().map_err(|error| error.to_string())?));
        fields.push(field.as_ref().clone().with_data_type(naive.clone()));
        names.push(field.name().clone());
    }
    if names.is_empty() {
        return Ok(None);
    }
    let batch = RecordBatch::try_new(Arc::new(Schema::new(fields)), columns)
        .map_err(|error| error.to_string())?;
    Ok(Some(Naive { batch, names }))
}

/// A batch whose instants in nanoseconds have no zone, and the names of those columns.
pub(super) struct Naive {
    batch: RecordBatch,
    names: Vec<String>,
}

/// Appends `naive` to `table` of `connection`, through a table of the session with the same
/// columns, those of `naive.names` without a zone: DuckDB gives it back exactly.
///
/// # Errors
///
/// Fails when DuckDB does.
pub(super) fn append(
    connection: &Connection,
    table: &str,
    naive: Naive,
) -> Result<(), duckdb::Error> {
    const PASSED: &str = "mergus_instants";
    let table = quote_identifier(table);
    let passed = quote_identifier(PASSED);
    let columns = naive.names.iter().map(|name| {
        let name = quote_identifier(name);
        sql!("CAST({name} AS TIMESTAMP_NS) AS {name}", name)
    });
    let create = sql!(
        "CREATE OR REPLACE TEMP TABLE {passed} AS \
         SELECT * REPLACE ({columns}) FROM main.{table} LIMIT 0",
        passed,
        columns = SqlText::join(columns, &sql!(", ")),
        table
    );
    connection.execute_batch(create.as_str())?;
    let mut appender = connection.appender_to_catalog_and_db(PASSED, "temp", "main")?;
    appender.append_record_batch(naive.batch)?;
    appender.flush()?;
    drop(appender);
    let insert = sql!(
        "INSERT INTO main.{table} SELECT * FROM temp.{passed}; DROP TABLE temp.{passed}",
        table,
        passed
    );
    connection.execute_batch(insert.as_str())
}
