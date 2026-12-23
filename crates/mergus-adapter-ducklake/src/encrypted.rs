//! A `Database` that attaches every catalog encrypted (MG-REQ-0515).

use arrow::record_batch::RecordBatch;
use mergus_adapter::AdapterError;
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Extension, LoadedExtension, PortError, ResultColumn, SessionLock, SqlText, SqlValue,
};

use crate::DuckLakeError;

/// A `Database` whose connections attach every DuckLake catalog encrypted.
pub struct Encrypted<'a>(pub &'a dyn Database);

impl Database for Encrypted<'_> {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(EncryptedConnection(self.0.connect(location)?)))
    }
}

/// A connection of [`Encrypted`].
struct EncryptedConnection(Box<dyn DatabaseConnection>);

impl DatabaseConnection for EncryptedConnection {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.0.interrupt_on(cancel);
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.0.lock(lock)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.0.query_arrow_each(sql, params, each)
    }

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

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.0.append_arrow(table, batch)
    }

    /// Attaches `catalog` encrypted, read-write: raw is never attached otherwise
    /// (MG-REQ-0515.3).
    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.0
            .attach_ducklake_encrypted(catalog, &DuckLakeAccess::default())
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
}

/// Whether `error` is the port's refusal of an unencrypted catalog.
#[must_use]
pub fn is_unencrypted(error: &AdapterError) -> bool {
    let AdapterError::Storage(inner) = error else {
        return false;
    };
    matches!(
        inner.downcast_ref::<DuckLakeError>(),
        Some(DuckLakeError::Port(PortError::UnencryptedCatalog { .. }))
    )
}

#[cfg(test)]
mod tests {
    use mergus_ports::{Database, DatabaseLocation, ResultColumn, SqlValue, sql};
    use mergus_sim::{DatabaseFaults, SimDatabase};

    use super::Encrypted;

    #[test]
    fn encrypted_connection_forwards_describe_and_create_empty_table() {
        let inner = SimDatabase::new(0, DatabaseFaults::default());
        let columns = vec![ResultColumn {
            name: "id".to_owned(),
            data_type: "BIGINT".to_owned(),
        }];
        let params = vec![SqlValue::Date(0)];
        inner.record_describe("SELECT id FROM raw.t", params.clone(), columns.clone());
        let mut connection = Encrypted(&inner)
            .connect(&DatabaseLocation::InMemory)
            .unwrap();
        connection
            .create_empty_table(Some("raw"), "t", &columns)
            .unwrap();
        assert_eq!(
            connection
                .describe(&sql!("SELECT id FROM raw.t"), &params)
                .unwrap(),
            columns
        );
        assert_eq!(
            inner.created(),
            [(Some("raw".to_owned()), "t".to_owned(), columns)]
        );
        assert_eq!(
            inner.described(),
            [("SELECT id FROM raw.t".to_owned(), params)]
        );
        // The default `create_empty_table` would run DDL through `execute` instead.
        assert!(inner.executed().is_empty());
    }
}
