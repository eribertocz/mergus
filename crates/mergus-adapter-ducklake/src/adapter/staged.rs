//! The rows written and not committed yet: their staging tables, and how a commit moves them into
//! the catalog.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use arrow::array::AsArray as _;
use arrow::datatypes::{Schema, SchemaRef};
use mergus_adapter::{AdapterError, BatchStream, VersionRef, WriteMode};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue, quote_identifier};

use super::{DuckLakeAdapter, StoreView};
use crate::error::port;
use crate::snapshots::single_int;
use crate::{DuckLakeError, sql};

/// How the table of the changes of one of raw ends.
const CHANGES: &str = "__changes";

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
        let others = self.beside.enter(connection, self.alias_name())?;
        let schemas: BTreeSet<&str> = self
            .staged
            .iter()
            .map(|staged| sql::parts(&staged.table).0)
            .chain(self.beside.views.iter().map(|it| sql::parts(&it.table).0))
            .collect();
        for schema in schemas {
            run(connection, &sql::create_schema(self.alias_name(), schema))?;
        }
        let views = self.beside.views.iter();
        let views: Vec<&StoreView> = views.filter(|it| !others.contains(&it.table)).collect();
        let mine = |staged: &&Staged| {
            !others.contains(&staged.table) && !self.beside.computes(&staged.table)
        };
        for staged in self.staged.iter().filter(mine) {
            let target = sql::qualified(self.alias_name(), &staged.table);
            let stage = quote_identifier(&staged.stage);
            if self.beside.has(&staged.table) {
                crate::views::leave(connection, (self.alias_name(), &staged.table))?;
                made_again(connection, (self.alias_name(), &staged.table), &stage)?;
            }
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
        crate::views::compute(connection, self.alias_name(), views)?;
        // A view has the rows of what it reads: no name of it is of an earlier version.
        let written: Vec<&str> = self
            .staged
            .iter()
            .filter(|staged| !self.beside.computes(&staged.table))
            .map(|staged| staged.table.as_str())
            .collect();
        crate::views::forget_names(connection, self.alias_name(), &self.beside.gone)?;
        let names = (&self.names[..], &self.beside.takes);
        crate::views::move_names(connection, self.alias_name(), names, &written)
    }

    /// What the next commit does, as its version says it (MG-REQ-0552.1): it names tables, and
    /// holds no value of a row.
    pub(super) fn what(&self) -> String {
        if self.beside.publication.is_some() {
            return "publication".to_owned();
        }
        let raw = |staged: &Staged| {
            let table = staged.table.strip_suffix(CHANGES).unwrap_or(&staged.table);
            table.starts_with("raw.").then(|| table.to_owned())
        };
        let loaded: BTreeSet<String> = self.staged.iter().filter_map(raw).collect();
        if !loaded.is_empty() {
            let tables: Vec<String> = loaded.into_iter().collect();
            return format!("load of {}", tables.join(", "));
        }
        let what = match self.beside.stored.is_empty() && self.beside.gone.is_empty() {
            true => "record of loads",
            false => "results",
        };
        what.to_owned()
    }

    /// Makes a version that changes no row, and returns it. DuckLake makes none of a transaction
    /// that changes nothing, and a comment needs a table, which a gold of copied entries lacks: an
    /// empty schema is created and dropped, each in a version, so that nothing is left of it. A run
    /// stopped between the two left the schema, which the next one drops.
    pub(super) fn empty_version(&mut self) -> Result<VersionRef, AdapterError> {
        for statement in sql::empty_schema(self.alias_name()) {
            self.session.transaction("empty version", |connection| {
                connection.execute(&statement, &[]).map_err(port)
            })?;
        }
        let version = match self.committed()? {
            Some(made) => made,
            None => self.newest()?,
        };
        Ok(VersionRef::new(version.to_string()))
    }

    /// Drops every staging table and forgets the staged writes.
    pub(super) fn drop_stages(&mut self) -> Result<(), AdapterError> {
        let staged = std::mem::take(&mut self.staged);
        self.session.stages().clear();
        let keys = staged.iter().filter_map(|staged| staged.keys.as_ref());
        let stages = staged.iter().map(|staged| &staged.stage);
        for stage in stages.chain(keys.map(|(stage, _)| stage)) {
            self.execute(&sql::drop_stage(&quote_identifier(stage)))?;
        }
        Ok(())
    }
}

/// Runs the statement `sql` without parameters.
pub(crate) fn run(
    connection: &mut dyn DatabaseConnection,
    sql: &SqlText,
) -> Result<(), AdapterError> {
    connection.execute(sql, &[]).map(|_| ()).map_err(port)
}

/// Drops `table` of the catalog `alias`, inside the open transaction, when its columns are not
/// those of `stage`: the table of the result of a model has the columns of that result and no
/// other.
fn made_again(
    connection: &mut dyn DatabaseConnection,
    (alias, table): (&str, &str),
    stage: &SqlText,
) -> Result<(), AdapterError> {
    if !has_table(connection, (alias, table))? {
        return Ok(());
    }
    let target = sql::qualified(alias, table);
    let mut columns = |table: &SqlText| {
        connection
            .describe(&sql::read_all(table), &[])
            .map_err(port)
    };
    if columns(&target)? != columns(stage)? {
        run(connection, &sql::drop_table(&target))?;
    }
    Ok(())
}

/// Whether the catalog `alias` has `table`, as the open transaction or a new one sees it.
pub(crate) fn has_table(
    connection: &mut dyn DatabaseConnection,
    (alias, table): (&str, &str),
) -> Result<bool, AdapterError> {
    let (schema, name) = sql::parts(table);
    let params = [alias, schema, name].map(|text| SqlValue::Text(text.to_owned()));
    let batches = connection
        .query_arrow(&sql::HAS_TABLE, &params)
        .map_err(port)?;
    Ok(single_int(&batches, &sql::HAS_TABLE)?.unwrap_or(0) > 0)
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
