//! The rows written and not committed yet: their staging tables, and how a commit moves them into
//! the catalog.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use arrow::array::AsArray as _;
use arrow::datatypes::{Schema, SchemaRef};
use mergus_adapter::{AdapterError, BatchStream, WriteMode};
use mergus_ports::{DatabaseConnection, SqlText, quote_identifier};

use super::DuckLakeAdapter;
use crate::error::port;
use crate::{DuckLakeError, sql};

/// Rows written to one table and not committed yet.
#[derive(Debug)]
pub(super) struct Staged {
    pub(super) table: String,
    pub(super) mode: WriteMode,
    pub(super) stage: String,
    pub(super) schema: SchemaRef,
    /// The staging table of the keys its rows replace, with the key columns; `None` for a
    /// write of the whole `mode`.
    pub(super) keys: Option<(String, Vec<String>)>,
}

impl DuckLakeAdapter {
    /// The name of a new staging table.
    pub(crate) fn next_stage(&self) -> String {
        format!(
            "mergus_stage_{}",
            self.next_stage.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Creates the staging table `stage` with `schema` and appends `data` to it.
    pub(crate) fn stage(
        &self,
        stage: &str,
        schema: &Schema,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let create = sql::create_stage(stage, schema)?;
        self.execute(&create)?;
        for batch in data {
            self.connection()
                .append_arrow(stage, &batch?)
                .map_err(port)?;
        }
        Ok(())
    }

    /// Moves every staged table into the catalog, inside the open transaction of `connection`.
    pub(super) fn publish(
        &self,
        connection: &mut dyn DatabaseConnection,
    ) -> Result<(), AdapterError> {
        let schemas: BTreeSet<&str> = self
            .staged
            .iter()
            .map(|staged| sql::parts(&staged.table).0)
            .collect();
        for schema in schemas {
            run(connection, &sql::create_schema(self.alias_name(), schema))?;
        }
        for staged in &self.staged {
            let target = sql::qualified(self.alias_name(), &staged.table);
            let stage = quote_identifier(&staged.stage);
            run(connection, &sql::create_target(&target, &stage))?;
            add_missing_columns(connection, &target, &staged.schema)?;
            if let Some((keys, key)) = &staged.keys {
                run(
                    connection,
                    &sql::delete_keys(&target, &quote_identifier(keys), key),
                )?;
            } else if staged.mode == WriteMode::Replace {
                run(connection, &sql::delete_all(&target))?;
            }
            run(connection, &sql::insert(&target, &stage))?;
        }
        let written: Vec<&str> = self
            .staged
            .iter()
            .map(|staged| staged.table.as_str())
            .collect();
        crate::views::move_names(connection, self.alias_name(), &self.names, &written)
    }

    /// Drops every staging table and forgets the staged writes.
    pub(super) fn drop_stages(&mut self) -> Result<(), AdapterError> {
        let staged = std::mem::take(&mut self.staged);
        let keys = staged.iter().filter_map(|staged| staged.keys.as_ref());
        let stages = staged.iter().map(|staged| &staged.stage);
        for stage in stages.chain(keys.map(|(stage, _)| stage)) {
            self.execute(&sql::drop_stage(&quote_identifier(stage)))?;
        }
        Ok(())
    }
}

/// Runs the statement `sql` without parameters.
pub(super) fn run(
    connection: &mut dyn DatabaseConnection,
    sql: &SqlText,
) -> Result<(), AdapterError> {
    connection.execute(sql, &[]).map(|_| ()).map_err(port)
}

/// Adds to `target` every column of `schema` it lacks, nullable, inside the open
/// transaction: the rows it holds have NULL in them (MG-REQ-0285.1).
fn add_missing_columns(
    connection: &mut dyn DatabaseConnection,
    target: &SqlText,
    schema: &Schema,
) -> Result<(), AdapterError> {
    let query = sql::column_names(target);
    let mut held = Vec::new();
    for batch in connection.query_arrow(&query, &[]).map_err(port)? {
        let names = batch
            .column(0)
            .as_string_opt::<i32>()
            .ok_or_else(|| DuckLakeError::UnexpectedRows(query.to_string()))?;
        held.extend(names.iter().flatten().map(str::to_owned));
    }
    for field in schema.fields() {
        if !held.iter().any(|name| name == field.name()) {
            run(connection, &sql::add_column(target, field)?)?;
        }
    }
    Ok(())
}
