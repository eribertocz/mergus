//! The reads of the adapter: a version whole, or the rows of it that a filter selects, both
//! in SQL and streamed (MG-REQ-0279, MG-REQ-0285.2).

use arrow::array::RecordBatchIterator;
use mergus_adapter::{AdapterError, BatchStream, RowFilter, StorageAdapter, VersionRef};
use mergus_ports::{SqlText, SqlValue, quote_identifier};

use crate::adapter::described;
use crate::error::port;
use crate::held::{has_text, typed};
use crate::snapshots::{single_int, snapshot_id};
use crate::stream::Rows;
use crate::{DuckLakeAdapter, sql};

impl DuckLakeAdapter {
    /// Reads the rows of `table` that `rows` selects by a predicate of SQL on the table, its
    /// values bound; keys are staged in a table of their own, which the read joins
    /// (MG-REQ-0285.2, MG-REQ-0007).
    pub(crate) fn read_rows(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        let target = sql::qualified(self.alias_name(), table);
        match rows {
            RowFilter::Load { column, load_id } | RowFilter::LoadsAfter { column, load_id } => {
                let after = matches!(rows, RowFilter::LoadsAfter { .. });
                let query = sql::read_loads(&target, column, after);
                let value = SqlValue::Text(load_id.clone());
                self.read(table, version, (query, Some(value)), None)
            }
            RowFilter::Keys(keys) => {
                let stage = self.next_stage();
                let schema = keys.schema();
                let key: Vec<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
                let batches = RecordBatchIterator::new([Ok(keys.clone())], schema.clone());
                self.stage(&stage, &schema, Box::new(batches))?;
                let stage = quote_identifier(&stage);
                let query = sql::read_keys(&target, &stage, &key);
                let drop = sql::drop_stage_if_exists(&stage);
                let read = self.read(table, version, (query, None), Some(drop.clone()));
                if read.is_err() {
                    // Best effort: the staging table lives in the memory of the session.
                    let _ = self.execute(&drop);
                }
                read
            }
            // A filter this adapter has no predicate for selects the rows as they pass.
            _ => rows.select(self.read_at(table, version)?),
        }
    }

    /// The rows of `query`, which reads `table` at the snapshot of `version` bound first and
    /// binds the value after it second, as DuckDB produces them, never the whole version
    /// (MG-REQ-0279). The statement `last` runs once they are read.
    pub(crate) fn read(
        &self,
        table: &str,
        version: &VersionRef,
        (query, value): (SqlText, Option<SqlValue>),
        last: Option<SqlText>,
    ) -> Result<BatchStream, AdapterError> {
        let unavailable = || AdapterError::VersionUnavailable {
            table: table.to_owned(),
            version: version.clone(),
        };
        let Some(id) = snapshot_id(version) else {
            return Err(unavailable());
        };
        if !self.exists(version)? {
            return Err(unavailable());
        }
        let params: Vec<SqlValue> = std::iter::once(SqlValue::Integer(id))
            .chain(value)
            .collect();
        let connection = self.connection().connect_again().map_err(port)?;
        let rows = match Rows::open(connection, query, params, last) {
            Ok(rows) => rows,
            // The version was made before the table: it has nothing of it (MG-REQ-0252).
            Err(_) if !self.holds(table, id)? => return Err(unavailable()),
            Err(error) => return Err(port(error)),
        };
        let said = || {
            let query = sql::read_at(&sql::qualified(self.alias_name(), table));
            let mut connection = self.connection();
            described(connection.as_mut(), &query, &[SqlValue::Integer(id)])
        };
        let schema = match rows.schema() {
            Some(given) if has_text(&given) => typed(&given, said()?.as_ref()),
            Some(given) => given,
            None => said()?,
        };
        Ok(Box::new(rows.with_schema(schema)))
    }

    /// Whether the catalog holds `table` at the snapshot `id`; a catalog that cannot tell
    /// holds it, so that the read that failed says why.
    pub(crate) fn holds(&self, table: &str, id: i64) -> Result<bool, AdapterError> {
        let query = sql::table_exists(self.session().tables());
        let at = SqlValue::Integer(id);
        let (schema, name) = sql::parts(table);
        let [schema, name] = [schema, name].map(|part| SqlValue::Text(part.to_owned()));
        let params = [schema, name, at.clone(), at];
        let Ok(rows) = self.connection().query_arrow(&query, &params) else {
            return Ok(true);
        };
        Ok(single_int(&rows, &query)? != Some(0))
    }
}
