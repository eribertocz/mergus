//! The `DuckLakeAdapter`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, MutexGuard};

use arrow::array::{AsArray, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{Field, Schema, SchemaRef};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, RowFilter, StorageAdapter,
    VersionRef, Versioning, WriteMode,
};
use mergus_contracts::canonical_json;
use mergus_ports::{
    Clock, Database, DatabaseConnection, DuckLakeCatalog, SqlText, SqlValue, quote_identifier,
};
use serde_json::json;

use crate::error::port;
use crate::session::DuckLakeSession;
use crate::snapshots::{self, snapshot_id};
use crate::{DuckLakeError, sql};

/// The write modes the adapter implements.
const WRITE_MODES: [WriteMode; 2] = [WriteMode::Append, WriteMode::Replace];

/// Rows written to one table and not committed yet.
#[derive(Debug)]
struct Staged {
    table: String,
    mode: WriteMode,
    stage: String,
    schema: SchemaRef,
    /// The staging table of the keys its rows replace, with the key columns; `None` for a
    /// write of the whole `mode`.
    keys: Option<(String, Vec<String>)>,
}

/// A storage adapter over one DuckLake catalog, reached through the `Database` port.
///
/// `write` stages rows in tables of the connection's in-memory database, outside the
/// catalog, so readers of the published version never see them (MG-REQ-0286). `commit`
/// moves every staged table into the catalog in one transaction, which DuckLake publishes as
/// one snapshot; the snapshot id is the [`VersionRef`].
pub struct DuckLakeAdapter {
    session: DuckLakeSession,
    clock: Arc<dyn Clock>,
    staged: Vec<Staged>,
    next_stage: AtomicU64,
}

impl DuckLakeAdapter {
    /// Opens a [`DuckLakeSession`] of `catalog` on `database` and the adapter over it.
    /// `clock` tells which snapshots are inside the rollback window.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the connection cannot be opened or the catalog
    /// cannot be attached.
    pub fn open(
        database: &dyn Database,
        catalog: &DuckLakeCatalog,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, AdapterError> {
        Ok(Self::on(DuckLakeSession::open(database, catalog)?, clock))
    }

    /// The adapter over `session`, whose connection it borrows for each call. `clock` tells
    /// which snapshots are inside the rollback window.
    #[must_use]
    pub fn on(session: DuckLakeSession, clock: Arc<dyn Clock>) -> Self {
        Self {
            session,
            clock,
            staged: Vec::new(),
            next_stage: AtomicU64::new(0),
        }
    }

    /// The session the adapter borrows its connection from.
    #[must_use]
    pub fn session(&self) -> &DuckLakeSession {
        &self.session
    }

    pub(crate) fn connection(&self) -> MutexGuard<'_, Box<dyn DatabaseConnection>> {
        self.session.connection()
    }

    /// The name the catalog is attached as.
    pub(crate) fn alias_name(&self) -> &str {
        self.session.alias()
    }

    fn alias(&self) -> SqlValue {
        SqlValue::Text(self.alias_name().to_owned())
    }

    /// Runs the query `sql` with `params`.
    fn query(&self, sql: &SqlText, params: &[SqlValue]) -> Result<Vec<RecordBatch>, AdapterError> {
        self.connection().query_arrow(sql, params).map_err(port)
    }

    /// Runs the statement `sql` without parameters.
    pub(crate) fn execute(&self, sql: &SqlText) -> Result<(), AdapterError> {
        self.connection()
            .execute(sql, &[])
            .map(|_| ())
            .map_err(port)
    }

    /// Returns whether `version` names a snapshot of the catalog.
    pub(crate) fn exists(&self, version: &VersionRef) -> Result<bool, AdapterError> {
        let Some(id) = snapshot_id(version) else {
            return Ok(false);
        };
        let rows = self.query(
            &sql::SNAPSHOT_EXISTS,
            &[self.alias(), SqlValue::Integer(id)],
        )?;
        let found = snapshots::single_int(&rows, &sql::SNAPSHOT_EXISTS)?;
        Ok(found.unwrap_or(0) > 0)
    }

    /// Returns the latest version of the catalog: its newest snapshot, or `None` when the
    /// catalog has no commit of Mergus yet, only the snapshot 0 DuckLake makes when it
    /// creates it.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the snapshots cannot be read.
    pub fn latest(&self) -> Result<Option<VersionRef>, AdapterError> {
        let newest = self.newest()?;
        Ok((newest > 0).then(|| VersionRef::new(newest.to_string())))
    }

    /// Returns the id of the latest snapshot of the catalog, as [`DuckLakeAdapter::latest`]
    /// names it: `None` when the catalog has no commit of Mergus yet.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the snapshots cannot be read.
    pub fn latest_snapshot(&self) -> Result<Option<i64>, AdapterError> {
        latest_snapshot(self.connection().as_mut(), self.alias_name())
    }

    /// Returns the id of the newest snapshot of the catalog.
    fn newest(&self) -> Result<i64, AdapterError> {
        newest(self.connection().as_mut(), self.alias_name())
    }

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

    /// Moves every staged table into the catalog, inside the open transaction.
    fn publish(&self) -> Result<(), AdapterError> {
        for staged in &self.staged {
            let target = sql::qualified(self.alias_name(), &staged.table);
            let stage = quote_identifier(&staged.stage);
            self.execute(&sql::create_target(&target, &stage))?;
            self.add_missing_columns(&target, &staged.schema)?;
            if let Some((keys, key)) = &staged.keys {
                self.execute(&sql::delete_keys(&target, &quote_identifier(keys), key))?;
            } else if staged.mode == WriteMode::Replace {
                self.execute(&sql::delete_all(&target))?;
            }
            self.execute(&sql::insert(&target, &stage))?;
        }
        self.execute(&sql::COMMIT)
    }

    /// Adds to `target` every column of `schema` it lacks, nullable, inside the open
    /// transaction: the rows it holds have NULL in them (MG-REQ-0285.1).
    fn add_missing_columns(&self, target: &SqlText, schema: &Schema) -> Result<(), AdapterError> {
        let query = sql::column_names(target);
        let mut held = Vec::new();
        for batch in self.query(&query, &[])? {
            let names = batch
                .column(0)
                .as_string_opt::<i32>()
                .ok_or_else(|| DuckLakeError::UnexpectedRows(query.to_string()))?;
            held.extend(names.iter().flatten().map(str::to_owned));
        }
        for field in schema.fields() {
            if !held.iter().any(|name| name == field.name()) {
                self.execute(&sql::add_column(target, field)?)?;
            }
        }
        Ok(())
    }

    /// Drops every staging table and forgets the staged writes.
    fn drop_stages(&mut self) -> Result<(), AdapterError> {
        let staged = std::mem::take(&mut self.staged);
        let keys = staged.iter().filter_map(|staged| staged.keys.as_ref());
        let stages = staged.iter().map(|staged| &staged.stage);
        for stage in stages.chain(keys.map(|(stage, _)| stage)) {
            self.execute(&sql::drop_stage(&quote_identifier(stage)))?;
        }
        Ok(())
    }
}

/// The schema of the result of `query` on `connection`, from its description: DuckDB returns no
/// batch for a result of no row, and a table restored from such a read keeps its columns
/// (MG-REQ-0902.3).
pub(crate) fn described(
    connection: &mut dyn DatabaseConnection,
    query: &SqlText,
    params: &[SqlValue],
) -> Result<SchemaRef, AdapterError> {
    let columns = connection.describe(query, params).map_err(port)?;
    let fields = columns
        .iter()
        .map(|column| {
            sql::TYPES
                .iter()
                .find(|(_, stored)| stored.as_str() == sql::stored_name(&column.data_type))
                .map(|(data_type, _)| Field::new(&column.name, data_type.clone(), true))
                .ok_or_else(|| DuckLakeError::UnexpectedRows(query.to_string()))
        })
        .collect::<Result<Vec<Field>, DuckLakeError>>()?;
    Ok(Arc::new(Schema::new(fields)))
}

/// Returns the id of the latest snapshot of the DuckLake catalog attached to `connection` as
/// `alias`, as [`DuckLakeAdapter::latest`] names it: `None` when the catalog has no commit of
/// Mergus yet. A reader that attached the catalog read-only finds it without an adapter.
///
/// # Errors
///
/// Returns [`AdapterError::Storage`] when the snapshots cannot be read.
pub fn latest_snapshot(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
) -> Result<Option<i64>, AdapterError> {
    let newest = newest(connection, alias)?;
    Ok((newest > 0).then_some(newest))
}

/// Returns the id of the newest snapshot of the catalog attached as `alias`.
fn newest(connection: &mut dyn DatabaseConnection, alias: &str) -> Result<i64, AdapterError> {
    let rows = connection
        .query_arrow(&sql::LATEST, &[SqlValue::Text(alias.to_owned())])
        .map_err(port)?;
    Ok(snapshots::single_int(&rows, &sql::LATEST)?
        .ok_or_else(|| DuckLakeError::UnexpectedRows(sql::LATEST.to_string()))?)
}

impl StorageAdapter for DuckLakeAdapter {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: true,
            concurrent_clients: false,
            exact_types: sql::TYPES
                .iter()
                .map(|(data_type, _)| data_type.clone())
                .collect(),
            write_modes: WRITE_MODES.to_vec(),
        }
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        if !WRITE_MODES.contains(&mode) {
            return Err(DuckLakeError::UnsupportedMode(mode).into());
        }
        let stage = self.next_stage();
        let schema = data.schema();
        self.stage(&stage, &schema, data)?;
        self.staged.push(Staged {
            table: table.to_owned(),
            mode,
            stage,
            schema,
            keys: None,
        });
        Ok(())
    }

    /// Stages `data` and the keys of `replaced`: `commit` deletes the rows of the keys, in
    /// SQL, and inserts `data`, so it changes no other row (MG-REQ-0285.2).
    fn write_rows(
        &mut self,
        table: &str,
        _version: Option<&VersionRef>,
        key: &[String],
        replaced: BatchStream,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let keys = self.next_stage();
        let columns = key
            .iter()
            .map(|column| replaced.schema().index_of(column))
            .collect::<Result<Vec<_>, _>>()?;
        let projected = Arc::new(replaced.schema().project(&columns)?);
        let batches = replaced.map(move |batch| batch?.project(&columns));
        let batches = Box::new(RecordBatchIterator::new(batches, projected.clone()));
        self.stage(&keys, &projected, batches)?;
        self.write(table, WriteMode::Replace, data)?;
        if let Some(staged) = self.staged.last_mut() {
            staged.keys = Some((keys, key.to_vec()));
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.execute(&sql::BEGIN)?;
        if let Err(error) = self.publish() {
            // The transaction already failed; the rollback only releases it.
            let _ = self.execute(&sql::ROLLBACK);
            return Err(error);
        }
        self.drop_stages()?;
        Ok(VersionRef::new(self.newest()?.to_string()))
    }

    /// DuckLake makes no snapshot of a transaction that changes nothing, and a comment needs a
    /// table, which a gold of copied entries lacks: an empty schema is created and dropped,
    /// each in a snapshot, so that nothing is left of it. A run stopped between the two left
    /// the schema, which the next one drops.
    fn snapshot(&mut self) -> Result<VersionRef, AdapterError> {
        for statement in sql::empty_schema(self.alias_name()) {
            self.execute(&statement)?;
        }
        Ok(VersionRef::new(self.newest()?.to_string()))
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        let unknown = || DuckLakeError::UnknownVersion(version.clone());
        let id = snapshot_id(version).ok_or_else(unknown)?;
        if !self.exists(version)? {
            return Err(unknown().into());
        }
        // Exactly these three keys, and never the catalog location (MG-REQ-0298).
        let recipe = json!({
            "format": "ducklake",
            "table": table,
            "version": id.to_string(),
        });
        Ok(PinRecipe::new(canonical_json(&recipe)))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let query = sql::read_at(&sql::qualified(self.alias_name(), table));
        self.read(table, version, (query, None), None)
    }

    fn read_rows_at(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        self.read_rows(table, version, rows)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        let rows = self.query(&sql::SNAPSHOTS, &[self.alias()])?;
        let all = snapshots::from_rows(&rows, &sql::SNAPSHOTS)?;
        let expirable = snapshots::expirable(&all, retention, self.clock.now());
        for id in &expirable {
            self.query(&sql::EXPIRE, &[self.alias(), SqlValue::Integer(*id)])?;
        }
        if !expirable.is_empty() {
            self.query(&sql::CLEANUP, &[self.alias()])?;
        }
        Ok(())
    }
}
