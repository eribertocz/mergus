//! The connection of one run to the gold of its world: the world's connection, where the
//! catalog is attached, with staging tables of the run's own, as on a connection of its own
//! (MG-REQ-0128).

use std::cell::Cell;
use std::collections::BTreeMap;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, Message, PortError, ResultColumn, SqlText, SqlValue, quote_identifier,
    quote_qualified, sql,
};

use crate::differential::real::Real;

/// The prefix of the adapter's staging tables.
pub const STAGE: &str = "mergus_stage_";

/// The connection of a world, where the catalog is attached.
pub type Shared = Arc<Mutex<Box<dyn DatabaseConnection>>>;

/// The connections no world holds: a world takes one, attaches its catalog and gives it back
/// when dropped, so DuckDB and its DuckLake extension load once per connection, not once per
/// seed. They are never closed: a static is not dropped, and closing DuckDB as a thread ends
/// can hang on Windows.
static CONNECTIONS: Mutex<Vec<Shared>> = Mutex::new(Vec::new());

thread_local! {
    /// Whether the last connection this thread gave back was clean: once in the pool, another
    /// thread may take it at once, so only this tells what the giving world left on it.
    static GIVEN_BACK_CLEAN: Cell<Option<bool>> = const { Cell::new(None) };
}

/// A connection no world holds, new or given back clean.
///
/// # Panics
///
/// Panics when DuckDB cannot be had.
pub fn take() -> Shared {
    let pooled = CONNECTIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .pop();
    pooled.unwrap_or_else(|| {
        let real = Real::find().expect("the scenarios publish gold on the real DuckDB");
        let connection = real.database.connect(&DatabaseLocation::InMemory).unwrap();
        Arc::new(Mutex::new(connection))
    })
}

/// Gives `shared` back for another world only when it carries nothing of the last: no
/// database attached but its own and no table, as a new connection, so that the next seed
/// replays exactly (MG-REQ-0198.3). The runs set no option and never `USE` another database;
/// the extension loaded is all a connection keeps.
pub fn give_back(shared: &Shared) {
    let clean = clean(shared);
    GIVEN_BACK_CLEAN.set(Some(clean));
    if clean {
        CONNECTIONS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(shared));
    }
}

/// Whether `shared` has no database attached but its own and no table.
pub fn clean(shared: &Shared) -> bool {
    let count = |sql: &SqlText| {
        let batches = locked(shared).query_arrow(sql, &[]).ok()?;
        let batch = batches.first()?;
        batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()?
            .iter()
            .next()?
    };
    let attached = count(&sql!(
        "SELECT count(*)::BIGINT FROM duckdb_databases() \
         WHERE NOT internal AND database_name <> 'memory'"
    ));
    let tables = count(&sql!("SELECT count(*)::BIGINT FROM duckdb_tables()"));
    attached == Some(0) && tables == Some(0)
}

/// The connection of a world, borrowed until the guard is dropped.
pub fn locked(shared: &Shared) -> MutexGuard<'_, Box<dyn DatabaseConnection>> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The `Database` of one run on the connection of its world.
pub struct RunDatabase {
    pub shared: Shared,
    pub alias: String,
    /// The prefix the run's staging tables take.
    pub stage: String,
}

impl Database for RunDatabase {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        if *location != DatabaseLocation::InMemory {
            return Err(PortError::Failed(Message::said(
                "a run of a scenario connects in memory only",
            )));
        }
        Ok(Box::new(RunConnection {
            shared: Arc::clone(&self.shared),
            alias: self.alias.clone(),
            stage: self.stage.clone(),
            transaction: false,
        }))
    }
}

/// A connection of one run: the world's, with staging tables of its own.
struct RunConnection {
    shared: Shared,
    alias: String,
    stage: String,
    /// Whether the run began a transaction it has not ended.
    transaction: bool,
}

impl RunConnection {
    /// `text` with the run's staging tables in place of the adapter's.
    fn own(&self, text: &str) -> String {
        text.replace(STAGE, &self.stage)
    }
}

impl DatabaseConnection for RunConnection {
    /// Another connection of the run, whose own staging tables, if any, go with it alone.
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            shared: Arc::clone(&self.shared),
            alias: self.alias.clone(),
            stage: format!("reader_{}", self.stage),
            transaction: false,
        }))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        let done =
            locked(&self.shared).execute(&SqlText::external(self.own(sql.as_str())), params)?;
        let first = sql.as_str().split_whitespace().next().unwrap_or_default();
        if first.eq_ignore_ascii_case("BEGIN") {
            self.transaction = true;
        } else if ["COMMIT", "ROLLBACK", "END"]
            .iter()
            .any(|word| first.eq_ignore_ascii_case(word))
        {
            self.transaction = false;
        }
        Ok(done)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        locked(&self.shared).query_arrow(&SqlText::external(self.own(sql.as_str())), params)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        locked(&self.shared).describe(&SqlText::external(self.own(sql.as_str())), params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        locked(&self.shared).append_arrow(&self.own(table), batch)
    }

    /// The world's catalog is attached already.
    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        if catalog.alias == self.alias {
            return Ok(());
        }
        locked(&self.shared).attach_ducklake(catalog)
    }

    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        locked(&self.shared).attach_ducklake_encrypted(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        locked(&self.shared).load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        locked(&self.shared).loaded_extensions()
    }
}

impl Drop for RunConnection {
    /// What a closed connection does: what it did not commit is rolled back, and its
    /// staging tables go.
    fn drop(&mut self) {
        let mut connection = locked(&self.shared);
        if self.transaction {
            let _ = connection.execute(&sql!("ROLLBACK"), &[]);
        }
        let pattern = SqlValue::Text(format!("{}%", self.stage));
        let tables = connection
            .query_arrow(
                &sql!(
                    "SELECT table_name FROM duckdb_tables() WHERE database_name = 'memory' \
                     AND table_name LIKE ?"
                ),
                &[pattern],
            )
            .unwrap_or_default();
        for batch in tables {
            let names = batch
                .column(0)
                .as_any()
                .downcast_ref::<arrow::array::StringArray>();
            for name in names.into_iter().flatten().flatten() {
                let name = quote_identifier(name);
                let drop = sql!("DROP TABLE IF EXISTS {name}", name);
                let _ = connection.execute(&drop, &[]);
            }
        }
    }
}

/// The rows of each of `tables` at the snapshot `at`, read in one query; `None` when one
/// of them cannot be read there.
pub fn read_tables(
    shared: &Shared,
    alias: &str,
    tables: &[String],
    at: i64,
) -> Option<BTreeMap<String, Vec<i64>>> {
    let mut params = Vec::new();
    let selects: Vec<SqlText> = tables
        .iter()
        .map(|table| {
            params.push(SqlValue::Text(table.clone()));
            params.push(SqlValue::Integer(at));
            let target = quote_qualified(&[alias, table]);
            sql!("SELECT ? AS t, n FROM {target} AT (VERSION => ?)", target)
        })
        .collect();
    if selects.is_empty() {
        return Some(BTreeMap::new());
    }
    let batches = locked(shared)
        .query_arrow(&SqlText::join(&selects, &sql!(" UNION ALL ")), &params)
        .ok()?;
    let mut contents: BTreeMap<String, Vec<i64>> = tables
        .iter()
        .map(|table| (table.clone(), Vec::new()))
        .collect();
    for batch in batches {
        let names = batch.column(0).as_any().downcast_ref::<StringArray>()?;
        let values = batch.column(1).as_any().downcast_ref::<Int64Array>()?;
        for (name, value) in names.iter().zip(values.iter()) {
            if let (Some(name), Some(value)) = (name, value) {
                contents.entry(name.to_owned()).or_default().push(value);
            }
        }
    }
    for rows in contents.values_mut() {
        rows.sort_unstable();
    }
    Some(contents)
}

#[test]
fn mg_req_0198_a_world_gives_back_its_connection_clean() {
    use mergus_adapter::WriteMode;
    use mergus_contracts::generated::mergus_manifest_v1::TableLevel;

    use crate::scenarios::world::{Checks, World};

    // A world that published gives back its connection with no catalog attached and no
    // table, as a new one: the next seed starts from nothing of it.
    let world = World::new(&[TableLevel::A]);
    let crash = Arc::new(mergus_sim::SimCrash::never());
    let files = crate::scenarios::files::RunFiles::new(&world.files, &crash, None);
    let faults = crate::scenarios::lake::GoldFaults::default();
    let mut gold = world.lake.open(&crash, None, faults, 1).unwrap();
    let writes = vec![Some((WriteMode::Replace, vec![1]))];
    world
        .publish(&files, &mut gold, 1, &writes, &mut Checks::default())
        .unwrap();
    drop(gold);
    let shared = world.lake.connection();
    assert!(!clean(&shared));
    drop(shared);
    drop(world);
    assert_eq!(GIVEN_BACK_CLEAN.take(), Some(true));
}
