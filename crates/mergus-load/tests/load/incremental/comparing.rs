//! The source connection of the tests: a simulated database that answers the reads of the
//! source, and a real DuckDB in memory, holding the same rows, for the statements of a
//! `compare`, which DuckDB runs (MG-REQ-0460.3).

#![cfg(test)]

use arrow::array::RecordBatch;
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, LoadedExtension,
    Message, PortError, ResultColumn, SqlText, SqlValue, sql,
};

/// What every table of a compare is named after.
const COMPARE: &str = "mergus_compare";

/// `inner`, whose statements of a compare run on a real DuckDB where `erp.sales` holds
/// `sales`.
pub fn comparing(
    inner: Box<dyn DatabaseConnection>,
    sales: RecordBatch,
) -> Box<dyn DatabaseConnection> {
    Box::new(Comparing {
        inner,
        sales,
        real: None,
    })
}

struct Comparing {
    inner: Box<dyn DatabaseConnection>,
    sales: RecordBatch,
    /// The real database, opened by the first compare.
    real: Option<Box<dyn DatabaseConnection>>,
}

impl Comparing {
    fn real(&mut self) -> Result<&mut Box<dyn DatabaseConnection>, PortError> {
        if self.real.is_none() {
            let database = RealDatabase::new(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")));
            let mut real = database.connect(&DatabaseLocation::InMemory)?;
            real.execute(&sql!("CREATE SCHEMA erp"), &[])?;
            real.execute(
                &sql!(
                    "CREATE TABLE erp.sales (sale_id BIGINT, amount BIGINT, \
                 updated_at TIMESTAMP, removed BOOLEAN)"
                ),
                &[],
            )?;
            real.execute(&sql!("CREATE TABLE rows_of_sales AS FROM erp.sales"), &[])?;
            real.append_arrow("rows_of_sales", &self.sales)?;
            real.execute(&sql!("INSERT INTO erp.sales FROM rows_of_sales"), &[])?;
            self.real = Some(real);
        }
        self.real
            .as_mut()
            .ok_or_else(|| PortError::Failed(Message::said("no real database")))
    }

    /// The connection that answers `sql`.
    fn of(&mut self, sql: &str) -> Result<&mut Box<dyn DatabaseConnection>, PortError> {
        if sql.contains(COMPARE) {
            self.real()
        } else {
            Ok(&mut self.inner)
        }
    }
}

impl DatabaseConnection for Comparing {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let real = self.real()?.connect_again()?;
        Ok(Box::new(Self {
            inner: self.inner.connect_again()?,
            sales: self.sales.clone(),
            real: Some(real),
        }))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.of(sql.as_str())?.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.of(sql.as_str())?.query_arrow(sql, params)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.of(sql.as_str())?.describe(sql, params)
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        self.of(table)?.create_empty_table(schema, table, columns)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.of(table)?.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}
