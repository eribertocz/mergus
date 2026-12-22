//! The reads of the adapter: a version whole, or the rows of it that a filter selects, both
//! in SQL and streamed (MG-REQ-0279, MG-REQ-0285.2).

use std::sync::Arc;

use arrow::array::RecordBatchIterator;
use arrow::datatypes::{Field, Schema, SchemaRef};
use mergus_adapter::{AdapterError, BatchStream, RowFilter, StorageAdapter, VersionRef};
use mergus_ports::{SqlValue, quote_identifier};

use crate::error::port;
use crate::snapshots::{single_int, snapshot_id};
use crate::stream::Rows;
use crate::{DuckLakeAdapter, DuckLakeError, sql};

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
        (query, value): (String, Option<SqlValue>),
        last: Option<String>,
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
        let schema = match rows.schema() {
            Some(schema) => schema,
            None => self.described(table, id)?,
        };
        Ok(Box::new(rows.with_schema(schema)))
    }

    /// Whether the catalog holds `table` at the snapshot `id`; a catalog that cannot tell
    /// holds it, so that the read that failed says why.
    fn holds(&self, table: &str, id: i64) -> Result<bool, AdapterError> {
        let query = sql::table_exists(self.alias_name());
        let at = SqlValue::Integer(id);
        let params = [SqlValue::Text(table.to_owned()), at.clone(), at];
        let Ok(rows) = self.connection().query_arrow(&query, &params) else {
            return Ok(true);
        };
        Ok(single_int(&rows, &query)? != Some(0))
    }

    /// The schema of `table` at the snapshot `id`, from its description: DuckDB returns no
    /// batch for a result of no row, and a table restored from such a read keeps its columns
    /// (MG-REQ-0902.3).
    fn described(&self, table: &str, id: i64) -> Result<SchemaRef, AdapterError> {
        let query = sql::read_at(&sql::qualified(self.alias_name(), table));
        let params = [SqlValue::Integer(id)];
        let columns = self.connection().describe(&query, &params).map_err(port)?;
        let fields = columns
            .iter()
            .map(|column| {
                sql::TYPES
                    .iter()
                    .find(|(_, stored)| *stored == sql::stored_name(&column.data_type))
                    .map(|(data_type, _)| Field::new(&column.name, data_type.clone(), true))
                    .ok_or_else(|| DuckLakeError::UnexpectedRows(query.clone()))
            })
            .collect::<Result<Vec<Field>, DuckLakeError>>()?;
        Ok(Arc::new(Schema::new(fields)))
    }
}
