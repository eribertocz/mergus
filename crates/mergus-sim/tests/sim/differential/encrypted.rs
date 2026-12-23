//! The real `Database` with every DuckLake catalog attached encrypted, as the runtime opens
//! its zones: DuckDB writes an encrypted catalog only through its secure crypto module.

use std::path::Path;

use arrow::record_batch::RecordBatch;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, MacroRun, PortError, PostgresSource, ResultColumn, SqlText, SqlValue,
};

/// A [`Database`] whose connections attach every DuckLake catalog encrypted, read-write and
/// at its latest snapshot.
pub struct Encrypted<'a>(pub &'a dyn Database);

impl Database for Encrypted<'_> {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Connection(self.0.connect(location)?)))
    }

    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        self.0.run_macros(script)
    }
}

/// A connection of [`Encrypted`].
struct Connection(Box<dyn DatabaseConnection>);

impl DatabaseConnection for Connection {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self(self.0.connect_again()?)))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.0.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.0.query_arrow(sql, params)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.0.query_arrow_each(sql, params, each)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.0.describe(sql, params)
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        self.0.create_empty_table(schema, table, columns)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.0.append_arrow(table, batch)
    }

    /// Attaches `catalog` encrypted, read-write, at its latest snapshot.
    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        let access = DuckLakeAccess {
            read_only: false,
            snapshot: None,
        };
        self.0.attach_ducklake_encrypted(catalog, &access)
    }

    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.0.attach_ducklake_encrypted(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.0.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.0.loaded_extensions()
    }

    fn attach_duckdb_file(&mut self, location: &Path) -> Result<(), PortError> {
        self.0.attach_duckdb_file(location)
    }

    fn attach_postgres(&mut self, source: &PostgresSource) -> Result<(), PortError> {
        self.0.attach_postgres(source)
    }

    fn detach(&mut self, alias: &str) -> Result<(), PortError> {
        self.0.detach(alias)
    }
}
