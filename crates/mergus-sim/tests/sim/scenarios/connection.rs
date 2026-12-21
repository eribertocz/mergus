//! The connection of one run to the gold of its world: the world's connection, where the
//! catalog is attached, with staging tables of the run's own, as on a connection of its own
//! (MG-REQ-0128).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, PortError, ResultColumn, SqlValue, quote_identifier,
};

/// The prefix of the adapter's staging tables.
pub const STAGE: &str = "mergus_stage_";

/// The connection of a world, where the catalog is attached.
pub type Shared = Arc<Mutex<Box<dyn DatabaseConnection>>>;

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
            return Err(PortError::Failed(
                "a run of a scenario connects in memory only".to_owned(),
            ));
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
    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize, PortError> {
        let done = locked(&self.shared).execute(&self.own(sql), params)?;
        let first = sql.split_whitespace().next().unwrap_or_default();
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
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        locked(&self.shared).query_arrow(&self.own(sql), params)
    }

    fn describe(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<ResultColumn>, PortError> {
        locked(&self.shared).describe(&self.own(sql), params)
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
            let _ = connection.execute("ROLLBACK", &[]);
        }
        let pattern = SqlValue::Text(format!("{}%", self.stage));
        let tables = connection
            .query_arrow(
                "SELECT table_name FROM duckdb_tables() WHERE database_name = 'memory' \
                 AND table_name LIKE ?",
                &[pattern],
            )
            .unwrap_or_default();
        for batch in tables {
            let names = batch
                .column(0)
                .as_any()
                .downcast_ref::<arrow::array::StringArray>();
            for name in names.into_iter().flatten().flatten() {
                // sql: identifiers quoted by quote_identifier
                let drop = format!("DROP TABLE IF EXISTS {}", quote_identifier(name));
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
    let selects: Vec<String> = tables
        .iter()
        .map(|table| {
            params.push(SqlValue::Text(table.clone()));
            params.push(SqlValue::Integer(at));
            let target = format!("{}.{}", quote_identifier(alias), quote_identifier(table));
            // sql: identifiers quoted by quote_identifier
            format!("SELECT ? AS t, n FROM {target} AT (VERSION => ?)")
        })
        .collect();
    if selects.is_empty() {
        return Some(BTreeMap::new());
    }
    let batches = locked(shared)
        .query_arrow(&selects.join(" UNION ALL "), &params)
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
