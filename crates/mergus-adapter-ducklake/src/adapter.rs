//! The `DuckLakeAdapter`.

mod beside;
mod staged;

use std::collections::BTreeSet;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, MutexGuard};

use arrow::array::{AsArray, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{Field, Schema, SchemaRef};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, RowFilter, StorageAdapter,
    VersionRef, Versioning, WriteMode,
};
use mergus_contracts::canonical_json;
use mergus_ports::{
    Clock, Database, DatabaseConnection, DuckLakeAccess, DuckLakeCatalog, SqlText, SqlValue, types,
};
use serde_json::json;

use crate::error::port;
use crate::session::DuckLakeSession;
use crate::snapshots::{self, snapshot_id};
use crate::{DuckLakeError, sql};

pub use beside::{Beside, Left, Publication};
pub(crate) use staged::has_table;
use staged::{Staged, run};

/// The write modes the adapter implements.
const WRITE_MODES: [WriteMode; 2] = [WriteMode::Append, WriteMode::Replace];

/// A name a commit gives to a physical table (MG-REQ-0544.1).
pub(crate) struct Named {
    pub(crate) name: String,
    pub(crate) physical: String,
    /// The snapshot it is read at; `None` for the latest one.
    pub(crate) version: Option<usize>,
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
    /// The names the next commit gives.
    names: Vec<Named>,
    /// What the next commit leaves beside the tables.
    beside: Beside,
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
        let access = DuckLakeAccess::default();
        let session = DuckLakeSession::open(database, catalog, &access)?;
        Ok(Self::on(session, clock))
    }

    /// The adapter over `session`, whose connection it borrows for each call. `clock` tells
    /// which snapshots are inside the rollback window.
    #[must_use]
    pub fn on(session: DuckLakeSession, clock: Arc<dyn Clock>) -> Self {
        Self {
            session,
            clock,
            staged: Vec::new(),
            names: Vec::new(),
            beside: Beside::default(),
            next_stage: AtomicU64::new(0),
        }
    }

    /// The session the adapter borrows its connection from.
    #[must_use]
    pub fn session(&self) -> &DuckLakeSession {
        &self.session
    }

    /// Leaves `beside` in the next commit, in the same transaction as the tables written.
    pub fn beside(&mut self, beside: Beside) {
        self.beside = beside;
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
        run(self.connection().as_mut(), sql)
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

    /// The values the text column `column` has in the rows of `table` at `version`.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::VersionUnavailable`] when `version` does not hold the table, and
    /// [`AdapterError::Storage`] when it cannot be read.
    pub fn distinct(
        &self,
        table: &str,
        column: &str,
        version: &VersionRef,
    ) -> Result<BTreeSet<String>, AdapterError> {
        let unavailable = || AdapterError::VersionUnavailable {
            table: table.to_owned(),
            version: version.clone(),
        };
        let id = snapshot_id(version).ok_or_else(unavailable)?;
        if !self.holds(table, id)? {
            return Err(unavailable());
        }
        let query = sql::distinct(&sql::qualified(self.alias_name(), table), column);
        let mut found = BTreeSet::new();
        for batch in self.query(&query, &[SqlValue::Integer(id)])? {
            let values = batch
                .column(0)
                .as_string_opt::<i32>()
                .ok_or_else(|| DuckLakeError::UnexpectedRows(query.to_string()))?;
            found.extend(values.iter().flatten().map(str::to_owned));
        }
        Ok(found)
    }

    /// Whether `table` holds at `version` the rows it held at the version `since`: no snapshot
    /// after the first, up to the second, inserted or deleted one, inlined rows included.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when a version is not a snapshot of the catalog, or the
    /// changes cannot be read.
    pub fn unchanged_since(
        &self,
        table: &str,
        since: &VersionRef,
        version: &VersionRef,
    ) -> Result<bool, AdapterError> {
        let snapshot = |version: &VersionRef| {
            snapshot_id(version).ok_or_else(|| DuckLakeError::UnknownVersion(version.clone()))
        };
        let (since, at) = (snapshot(since)?, snapshot(version)?);
        if at <= since {
            return Ok(true);
        }
        let (schema, name) = sql::parts(table);
        let [schema, name] = [schema, name].map(|text| SqlValue::Text(text.to_owned()));
        let [first, last] = [since.saturating_add(1), at].map(SqlValue::Integer);
        let params = [self.alias(), schema, name, first, last];
        let rows = self.query(&sql::CHANGES, &params)?;
        Ok(snapshots::single_int(&rows, &sql::CHANGES)? == Some(0))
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

    /// Returns the id of the last snapshot this connection committed, `None` before the first.
    fn committed(&self) -> Result<Option<i64>, AdapterError> {
        let rows = self.query(&sql::COMMITTED, &[self.alias()])?;
        Ok(snapshots::single_int(&rows, &sql::COMMITTED)?)
    }

    /// Forgets what was written and not committed, and what was to go with it.
    fn forget(&mut self) -> Result<(), AdapterError> {
        self.names.clear();
        self.beside = Beside::default();
        self.drop_stages()
    }

    /// Returns the id of the newest snapshot of the catalog.
    fn newest(&self) -> Result<i64, AdapterError> {
        newest(self.connection().as_mut(), self.alias_name())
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
            types::field(&column.name, &column.data_type)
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
pub(crate) fn newest(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
) -> Result<i64, AdapterError> {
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
            concurrent_clients: true,
            exact_types: sql::exact_types(),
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
        self.session
            .stages()
            .insert(table.to_owned(), stage.clone());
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
        let before = self.committed()?;
        self.session
            .transaction(&self.what(), |connection| self.publish(connection))?;
        self.forget()?;
        // Another writer may have committed since: the version of this commit is its own, and one
        // that changed nothing made none.
        let made = self.committed()?;
        let version = match made.filter(|made| Some(*made) != before) {
            Some(made) => made,
            None => self.newest()?,
        };
        Ok(VersionRef::new(version.to_string()))
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.forget()
    }

    fn name_table(
        &mut self,
        name: &str,
        physical: &str,
        version: Option<&VersionRef>,
    ) -> Result<(), AdapterError> {
        self.names.push(Named {
            name: name.to_owned(),
            physical: physical.to_owned(),
            version: version.and_then(|version| version.as_str().parse().ok()),
        });
        Ok(())
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        let unknown = || DuckLakeError::UnknownVersion(version.clone());
        let id = snapshot_id(version).ok_or_else(unknown)?;
        if !version.is_next() && !self.exists(version)? {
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
