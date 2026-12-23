//! The stored intermediates of a raw catalog (MG-REQ-0526): their tables, in the schema
//! `intermediate` apart from the raw tables, and `intermediate.mergus_stored`, one row per
//! table. A table's rows and its row are written in one transaction of the catalog.

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::SchemaRef;
use mergus_adapter::{AdapterError, BatchStream};
use mergus_ports::{CancelToken, DatabaseConnection, PortError, SqlText, SqlValue, Timestamp};

use crate::DuckLakeError;
use crate::adapter::described;
use crate::error::port;
use crate::session::DuckLakeSession;
use crate::snapshots::{int_column, single_int};
use crate::sql;

/// The staging table of the rows of a stored intermediate, in the connection's memory.
const STAGE: &str = "mergus_stage_intermediate";

/// The nanoseconds of a microsecond, the unit of the times of the catalog.
const NANOS: i128 = 1_000;

/// One row of `intermediate.mergus_stored`: one stored table (MG-REQ-0526.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRow {
    /// Its table, in the schema `intermediate`: `<model>__<h>`.
    pub physical: String,
    /// The model it is the result of.
    pub model: String,
    /// The fingerprint of the model whose rows it holds.
    pub fingerprint: String,
    /// The environment that wrote it.
    pub environment: String,
    /// When it was written, to the microsecond.
    pub written_at: Timestamp,
    /// When a run last read it or found it current, to the microsecond.
    pub used_at: Timestamp,
}

/// The stored intermediates of the catalog a [`DuckLakeSession`] attached.
pub struct IntermediateTables {
    session: DuckLakeSession,
}

impl IntermediateTables {
    /// The stored intermediates of the catalog of `session`.
    #[must_use]
    pub fn on(session: DuckLakeSession) -> Self {
        Self { session }
    }

    /// Makes every later statement stop once `cancel` is set.
    pub fn interrupt_on(&self, cancel: &CancelToken) {
        self.session.connection().interrupt_on(cancel);
    }

    /// Every row of `mergus_stored`, by table name; none when the catalog has never stored an
    /// intermediate. Creates nothing, so a catalog attached read-only is enough.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be read.
    pub fn rows(&self) -> Result<Vec<StoredRow>, AdapterError> {
        let mut connection = self.session.connection();
        if !self.has_rows(connection.as_mut())? {
            return Ok(Vec::new());
        }
        let query = sql::stored_rows(self.session.alias());
        let batches = connection.query_arrow(&query, &[]).map_err(port)?;
        let texts = |index| text_column(&batches, index, &query);
        let times = |index| int_column(&batches, index, &query);
        let columns = [texts(0)?, texts(1)?, texts(2)?, texts(3)?];
        let (written, used) = (times(4)?, times(5)?);
        let [physicals, models, fingerprints, environments] = columns;
        let rows = physicals
            .into_iter()
            .zip(models)
            .zip(fingerprints.into_iter().zip(environments))
            .zip(written.into_iter().zip(used));
        Ok(rows
            .map(
                |(((physical, model), (fingerprint, environment)), (written, used))| StoredRow {
                    physical,
                    model,
                    fingerprint,
                    environment,
                    written_at: timestamp(written),
                    used_at: timestamp(used),
                },
            )
            .collect())
    }

    /// Replaces the table and the row of `row` with `data`, in one transaction, creating the
    /// schema and `mergus_stored` the first time (MG-REQ-0526.2). Writes nothing and returns
    /// `false` when the table has a row whose environment `replaces` refuses (MG-REQ-0526.4),
    /// read in that same transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when a column has a type the catalog does not store
    /// exactly, or a statement fails; the catalog is then as it was.
    pub fn replace(
        &self,
        row: &StoredRow,
        replaces: &dyn Fn(&str) -> bool,
        data: BatchStream,
    ) -> Result<bool, AdapterError> {
        let mut connection = self.session.connection();
        let connection = connection.as_mut();
        run(connection, &sql::create_stage(STAGE, &data.schema())?, &[])?;
        for batch in data {
            connection.append_arrow(STAGE, &batch?).map_err(port)?;
        }
        let replaced = transaction(connection, |connection| {
            self.publish(connection, row, replaces)
        });
        // The connection holds the rows until the stage is gone, whatever the transaction
        // did: its own error is the one to report.
        let dropped = run(connection, &sql::drop_stage(&quoted_stage()), &[]);
        let replaced = replaced?;
        dropped.map(|()| replaced)
    }

    /// Moves the stage into the table of `row`, inside the open transaction.
    fn publish(
        &self,
        connection: &mut dyn DatabaseConnection,
        row: &StoredRow,
        replaces: &dyn Fn(&str) -> bool,
    ) -> Result<bool, AdapterError> {
        let alias = self.session.alias();
        for statement in sql::create_stored(alias) {
            run(connection, &statement, &[])?;
        }
        let physical = [SqlValue::Text(row.physical.clone())];
        let query = sql::stored_environment(alias);
        let batches = connection.query_arrow(&query, &physical).map_err(port)?;
        let owners = text_column(&batches, 0, &query)?;
        if owners.iter().any(|environment| !replaces(environment)) {
            return Ok(false);
        }
        let target = sql::intermediate(alias, &row.physical);
        run(connection, &sql::drop_table(&target), &[])?;
        run(
            connection,
            &sql::create_filled(&target, &quoted_stage()),
            &[],
        )?;
        run(connection, &sql::delete_stored(alias), &physical)?;
        let values = [
            &row.physical,
            &row.model,
            &row.fingerprint,
            &row.environment,
        ]
        .map(|text| SqlValue::Text(text.clone()));
        let times = [row.written_at, row.used_at].map(bound);
        let params: Vec<SqlValue> = values.into_iter().chain(times).collect();
        run(connection, &sql::insert_stored(alias), &params)?;
        Ok(true)
    }

    /// Sets `used_at` to `at` in the row of each of `tables`, in one transaction
    /// (MG-REQ-0526.3).
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when a statement fails.
    pub fn used(&self, tables: &[String], at: Timestamp) -> Result<(), AdapterError> {
        let mut connection = self.session.connection();
        let update = sql::use_stored(self.session.alias());
        transaction(connection.as_mut(), |connection| {
            for table in tables {
                let params = [bound(at), SqlValue::Text(table.clone())];
                run(connection, &update, &params)?;
            }
            Ok(())
        })
    }

    /// Calls `each` with each batch of the rows of `table`, as DuckDB gives them, and returns
    /// their schema, which a table of no row has too.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the table cannot be read, or `each` fails.
    pub fn read(
        &self,
        table: &str,
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<SchemaRef, AdapterError> {
        let mut connection = self.session.connection();
        let query = sql::read_all(&sql::intermediate(self.session.alias(), table));
        let mut schema = None;
        connection
            .query_arrow_each(&query, &[], &mut |batch| {
                schema.get_or_insert_with(|| batch.schema());
                each(batch)
            })
            .map_err(port)?;
        match schema {
            Some(schema) => Ok(schema),
            None => described(connection.as_mut(), &query, &[]),
        }
    }

    /// Drops every table whose `used_at` is before `before`, with its row, in one transaction,
    /// and returns their names in order (MG-REQ-0526.5). Creates nothing in a catalog that has
    /// never stored an intermediate.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when a statement fails; nothing is then dropped.
    pub fn drop_unused(&self, before: Timestamp) -> Result<Vec<String>, AdapterError> {
        let rows = self.rows()?;
        let unused: Vec<String> = rows
            .into_iter()
            .filter(|row| row.used_at < before)
            .map(|row| row.physical)
            .collect();
        if unused.is_empty() {
            return Ok(unused);
        }
        let alias = self.session.alias();
        let mut connection = self.session.connection();
        transaction(connection.as_mut(), |connection| {
            for table in &unused {
                run(
                    connection,
                    &sql::drop_table(&sql::intermediate(alias, table)),
                    &[],
                )?;
                let physical = [SqlValue::Text(table.clone())];
                run(connection, &sql::delete_stored(alias), &physical)?;
            }
            Ok(())
        })?;
        Ok(unused)
    }

    /// Whether the catalog has the table `mergus_stored`.
    fn has_rows(&self, connection: &mut dyn DatabaseConnection) -> Result<bool, AdapterError> {
        let params = [
            self.session.alias(),
            sql::INTERMEDIATE_SCHEMA,
            sql::STORED_TABLE,
        ]
        .map(|text| SqlValue::Text(text.to_owned()));
        let batches = connection
            .query_arrow(&sql::HAS_TABLE, &params)
            .map_err(port)?;
        Ok(single_int(&batches, &sql::HAS_TABLE)?.unwrap_or(0) > 0)
    }
}

/// Runs `work` in a transaction of `connection`, committed when it succeeds and rolled back
/// when it fails.
fn transaction<T>(
    connection: &mut dyn DatabaseConnection,
    work: impl FnOnce(&mut dyn DatabaseConnection) -> Result<T, AdapterError>,
) -> Result<T, AdapterError> {
    run(connection, &sql::BEGIN, &[])?;
    let done = work(connection).and_then(|done| run(connection, &sql::COMMIT, &[]).map(|()| done));
    if done.is_err() {
        // The transaction already failed; the rollback only releases it.
        let _ = run(connection, &sql::ROLLBACK, &[]);
    }
    done
}

/// Runs the statement `sql` with `params`.
fn run(
    connection: &mut dyn DatabaseConnection,
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<(), AdapterError> {
    connection.execute(sql, params).map(|_| ()).map_err(port)
}

/// The staging table, quoted.
fn quoted_stage() -> SqlText {
    mergus_ports::quote_identifier(STAGE)
}

/// `at` as a bound `TIMESTAMPTZ`.
fn bound(at: Timestamp) -> SqlValue {
    let micros = at.unix_nanos().div_euclid(NANOS);
    SqlValue::TimestampTz(i64::try_from(micros).unwrap_or(i64::MAX))
}

/// The time `micros` microseconds after the Unix epoch.
fn timestamp(micros: i64) -> Timestamp {
    Timestamp::from_unix_nanos(i128::from(micros).saturating_mul(NANOS))
}

/// The values of column `index` of `batches`, which must be `VARCHAR` without NULL.
fn text_column(
    batches: &[RecordBatch],
    index: usize,
    query: &SqlText,
) -> Result<Vec<String>, DuckLakeError> {
    let mut values = Vec::new();
    for batch in batches {
        let column = batch
            .columns()
            .get(index)
            .and_then(|column| column.as_string_opt::<i32>())
            .ok_or_else(|| DuckLakeError::UnexpectedRows(query.to_string()))?;
        values.extend(column.iter().flatten().map(str::to_owned));
    }
    Ok(values)
}
