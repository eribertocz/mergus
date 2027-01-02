//! The stored intermediates of a store: their tables, in the schema `intermediate`, and
//! `mergus.stored`, one row for each stored result. [`crate::Beside`] writes a table and its row
//! in one transaction.

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::SchemaRef;
use mergus_adapter::AdapterError;
use mergus_ports::{CancelToken, Message, PortError, SqlText, SqlValue, Timestamp};

use crate::adapter::{described, has_table};
use crate::error::port;
use crate::held::{typed, with_types};
use crate::session::DuckLakeSession;
use crate::snapshots::{int_column, single_int};
use crate::{DuckLakeError, sql};

/// The nanoseconds of a microsecond, the unit of the times of the catalog.
const NANOS: i128 = 1_000;

/// One row of `mergus.stored`: one stored result (MG-REQ-0531.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRow {
    /// Its table: `<model>__<h>` in the schema `intermediate`, `gold.<model>__<h>` in gold.
    pub physical: String,
    /// The model it is the result of.
    pub model: String,
    /// The fingerprint of the model whose rows it holds.
    pub fingerprint: String,
    /// The environment that wrote it.
    pub environment: String,
    /// When it was written, to the microsecond.
    pub written_at: Timestamp,
}

impl StoredRow {
    /// Its table with its schema.
    #[must_use]
    pub fn table(&self) -> String {
        with_schema(&self.physical)
    }
}

/// The table of the stored result `physical`, with its schema.
fn with_schema(physical: &str) -> String {
    if physical.contains('.') {
        physical.to_owned()
    } else {
        format!("{}{physical}", sql::INTERMEDIATE)
    }
}

/// The stored intermediates of the store a [`DuckLakeSession`] attached.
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

    /// Every row of `mergus.stored`, by table name; none when the catalog has never stored a
    /// result. Creates nothing, so a catalog attached read-only is enough.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be read.
    pub fn rows(&self) -> Result<Vec<StoredRow>, AdapterError> {
        let mut connection = self.session.connection();
        if !has_table(connection.as_mut(), (self.session.alias(), sql::STORED))? {
            return Ok(Vec::new());
        }
        let query = sql::stored_rows(self.session.alias());
        let batches = connection.query_arrow(&query, &[]).map_err(port)?;
        let texts = |index| text_column(&batches, index, &query);
        let times = |index| int_column(&batches, index, &query);
        let columns = [texts(0)?, texts(1)?, texts(2)?, texts(3)?];
        let written = times(4)?;
        let [physicals, models, fingerprints, environments] = columns;
        let rows = physicals
            .into_iter()
            .zip(models)
            .zip(fingerprints.into_iter().zip(environments))
            .zip(written);
        Ok(rows
            .map(
                |(((physical, model), (fingerprint, environment)), written)| StoredRow {
                    physical,
                    model,
                    fingerprint,
                    environment,
                    written_at: timestamp(written),
                },
            )
            .collect())
    }

    /// Whether the store gives a table the name `name`, with its schema (MG-REQ-0544.1).
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be read.
    pub fn has_name(&self, name: &str) -> Result<bool, AdapterError> {
        let (schema, view) = sql::parts(name);
        let params = [self.session.alias(), schema, view];
        let params = params.map(|text| SqlValue::Text(text.to_owned()));
        let mut connection = self.session.connection();
        let rows = connection
            .query_arrow(&sql::HAS_VIEW, &params)
            .map_err(port)?;
        Ok(single_int(&rows, &sql::HAS_VIEW)?.unwrap_or(0) > 0)
    }

    /// Calls `each` with each batch of the rows of the result `table`, as DuckDB gives them, and returns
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
        let query = sql::read_all(&crate::qualified_table(
            self.session.alias(),
            &with_schema(table),
        ));
        let described = described(connection.as_mut(), &query, &[])?;
        let unread = |error| PortError::Failed(Message::said(error));
        let mut schema = None;
        connection
            .query_arrow_each(&query, &[], &mut |batch| {
                let schema = schema.get_or_insert_with(|| typed(&batch.schema(), &described));
                each(with_types(batch, schema).map_err(unread)?)
            })
            .map_err(port)?;
        Ok(schema.unwrap_or(described))
    }
}

/// `at` as a bound `TIMESTAMPTZ`.
pub(crate) fn bound(at: Timestamp) -> SqlValue {
    let micros = at.unix_nanos().div_euclid(NANOS);
    SqlValue::TimestampTz(i64::try_from(micros).unwrap_or(i64::MAX))
}

/// The time `micros` microseconds after the Unix epoch.
pub(crate) fn timestamp(micros: i64) -> Timestamp {
    Timestamp::from_unix_nanos(i128::from(micros).saturating_mul(NANOS))
}

/// The values of column `index` of `batches`, which must be `VARCHAR` without NULL.
pub(crate) fn text_column(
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
