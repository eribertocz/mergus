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
    use std::sync::{Arc, Mutex};

    use arrow::record_batch::RecordBatch;
    use mergus_ports::{
        CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess,
        DuckLakeCatalog, Extension, LoadedExtension, PortError, ResultColumn, SessionLock, SqlText,
        SqlValue, sql,
    };
    use mergus_sim::{DatabaseFaults, SimDatabase};

    use mergus_adapter::AdapterError;

    use super::{Encrypted, EncryptedConnection, is_unencrypted};
    use crate::DuckLakeError;

    #[test]
    fn mg_req_0515_3_only_the_refusal_of_an_unencrypted_catalog_is_one() {
        let refused = |error: PortError| AdapterError::from(DuckLakeError::Port(error));
        assert!(is_unencrypted(&refused(PortError::UnencryptedCatalog {
            catalog: "raw.ducklake".to_owned(),
        })));
        assert!(!is_unencrypted(&refused(PortError::Cancelled)));
        assert!(!is_unencrypted(&AdapterError::Storage("other".into())));
    }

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

    /// What reached a connection.
    type Seen = Arc<Mutex<Vec<String>>>;

    /// A connection that writes down what reaches it.
    struct Written(Seen);

    impl Written {
        fn note(&self, call: String) {
            self.0.lock().unwrap().push(call);
        }
    }

    impl DatabaseConnection for Written {
        fn interrupt_on(&mut self, cancel: &CancelToken) {
            self.note(format!("interrupt_on {}", cancel.is_cancelled()));
        }
        fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
            self.note(format!("lock {:?}", lock.allowed_paths));
            Ok(())
        }
        fn execute(&mut self, _: &SqlText, _: &[SqlValue]) -> Result<usize, PortError> {
            Ok(0)
        }
        fn query_arrow(
            &mut self,
            _: &SqlText,
            _: &[SqlValue],
        ) -> Result<Vec<RecordBatch>, PortError> {
            Ok(Vec::new())
        }
        fn append_arrow(&mut self, _: &str, _: &RecordBatch) -> Result<(), PortError> {
            Ok(())
        }
        fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
            self.note(format!("unencrypted {}", catalog.alias));
            Ok(())
        }
        fn attach_ducklake_encrypted(
            &mut self,
            catalog: &DuckLakeCatalog,
            _: &DuckLakeAccess,
        ) -> Result<(), PortError> {
            self.note(format!("encrypted {}", catalog.alias));
            Ok(())
        }
        fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
            self.note(format!("load {extension:?}"));
            Ok(())
        }
        fn loaded_extensions(&self) -> Vec<LoadedExtension> {
            vec![LoadedExtension {
                extension: Extension::DuckLake,
                version: "1".to_owned(),
            }]
        }
    }

    /// Every method with a default that would hide it reaches the connection inside, and a
    /// catalog is attached encrypted in both ways (MG-REQ-0515.1).
    #[test]
    fn mg_req_0515_the_encrypted_connection_forwards_every_call() {
        let seen = Seen::default();
        let mut connection = EncryptedConnection(Box::new(Written(Arc::clone(&seen))));
        let cancel = CancelToken::new();
        cancel.cancel();
        connection.interrupt_on(&cancel);
        let lock = SessionLock {
            allowed_paths: vec!["a.parquet".to_owned()],
            allowed_directories: Vec::new(),
        };
        connection.lock(&lock).unwrap();
        let mut catalog = DuckLakeCatalog {
            alias: "raw".to_owned(),
            metadata: "raw.ducklake".to_owned(),
            data_path: "data".to_owned(),
        };
        connection.attach_ducklake(&catalog).unwrap();
        catalog.alias = "ops".to_owned();
        let access = DuckLakeAccess::default();
        connection
            .attach_ducklake_encrypted(&catalog, &access)
            .unwrap();
        connection.load_extension(Extension::DuckLake).unwrap();
        assert_eq!(connection.loaded_extensions().len(), 1);
        let calls = [
            "interrupt_on true",
            "lock [\"a.parquet\"]",
            "encrypted raw",
            "encrypted ops",
            "load DuckLake",
        ];
        assert_eq!(*seen.lock().unwrap(), calls);
    }
}
