//! No text of a store in PostgreSQL holds its connection (MG-REQ-0145, MG-REQ-1002).

use crate::real::{RealDatabase, RealEnvironment};
use crate::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Environment,
    Extension, PortError, SqlValue, sql, without_credentials,
};

/// Connections with a password to a port where nobody listens, and ones that cannot be read, whose
/// pieces `libpq` repeats.
const NOBODY: [&str; 7] = [
    "host=127.0.0.1 port=1 user=ana password=hunter2 dbname=lake",
    "host=127.0.0.1 port=1 user=ana password='it\\'s \": hunter2' dbname=lake",
    "postgresql://ana:hunter2@127.0.0.1:1/lake?sslmode=disable",
    "host=127.0.0.1 port=1 user=ana password=my hunter2 dbname=lake",
    "postgresql://ana:hunter2 @127.0.0.1:1:hunter2/lake",
    "postgresql://ana:hunter2/@127.0.0.1:1/lake",
    "postgresql://ana:1?hunter2@127.0.0.1:1/lake",
];

/// A session that has what a store in PostgreSQL needs; `None` where it cannot be had.
fn session() -> Option<Box<dyn DatabaseConnection>> {
    let ci = RealEnvironment.var("CI").is_some();
    let database = RealDatabase::new(&RealEnvironment.cache_dir()?);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for extension in [Extension::Postgres, Extension::DuckLake] {
        match session.load_extension(extension) {
            Err(PortError::ExtensionUnavailable { .. }) if !ci => return None,
            loaded => loaded.unwrap(),
        }
    }
    Some(session)
}

/// Fails when a text of `error` holds something of the user or of the password.
fn assert_hidden(error: &PortError, connection: &str) {
    for text in [error.to_string(), format!("{error:?}")] {
        for secret in ["hunter2", "ana"] {
            assert!(!text.contains(secret), "{connection}: {text}");
        }
    }
}

#[test]
fn mg_req_1002_a_store_not_reached_does_not_tell_its_connection() {
    let Some(mut session) = session() else { return };
    for connection in NOBODY {
        let catalog = DuckLakeCatalog {
            alias: "store".to_owned(),
            metadata: format!("postgres:{connection}"),
            data_path: "data".to_owned(),
            encrypted: false,
        };
        for read_only in [true, false] {
            let access = DuckLakeAccess {
                read_only,
                snapshot: None,
            };
            let error = session.attach_ducklake(&catalog, &access).unwrap_err();
            assert_hidden(&error, connection);
            let told = without_credentials(connection);
            assert!(error.to_string().contains(&told), "{error}");
        }
    }
}

/// The same for a statement that attaches a database of PostgreSQL itself.
#[test]
fn mg_req_1002_a_database_not_reached_does_not_tell_its_connection() {
    let Some(mut session) = session() else { return };
    for connection in NOBODY {
        let attach = sql!("ATTACH ? AS server (TYPE postgres)");
        let given = [SqlValue::Text(connection.to_owned())];
        let error = session.execute(&attach, &given).unwrap_err();
        assert_hidden(&error, connection);
    }
}
