//! No text of a store in PostgreSQL holds its connection (MG-REQ-0145, MG-REQ-1002).

use super::store::without_connection;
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
    for extension in [Extension::Postgres, Extension::Httpfs, Extension::DuckLake] {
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
            writer: None,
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

/// MG-REQ-1002: what a connection that did not open tells of its server, and of nothing else.
#[test]
fn mg_req_1002_only_the_server_of_a_connection_is_told() {
    let failed = "IO Error: Unable to connect to Postgres at \"host=db password=hunter2\": \
                  connection to server at \"db\" (10.0.0.1), port 5432 failed: FATAL: no user ana";
    let told = "IO Error: Unable to connect to Postgres: connection to server at \"db\" (10.0.0.1), \
                port 5432 failed";
    assert_eq!(without_connection(failed), told);
    let other = "IO Error: the disk is full";
    assert_eq!(without_connection(other), other);
    let unread = "Invalid Input Error: Failed to parse connection string \"password=hunter2\"";
    let told = "Invalid Input Error: Failed to parse connection string";
    assert_eq!(without_connection(unread), told);
}

/// MG-REQ-0543.3: a store is attached as it was made, and the other way is told and attaches
/// nothing.
#[test]
fn mg_req_0543_3_a_store_is_encrypted_or_not_as_it_was_made() {
    let Some(mut session) = session() else { return };
    let folder = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-encrypted");
    let access = DuckLakeAccess::default();
    for made in [false, true] {
        let file = folder.join(format!("{made}.sqlite"));
        let catalog = |encrypted| DuckLakeCatalog {
            alias: "store".to_owned(),
            metadata: format!("sqlite:{}", file.display()),
            data_path: format!("{}/", folder.join("data").display()),
            encrypted,
            writer: None,
        };
        let detach = sql!("DETACH store");
        session.attach_ducklake(&catalog(made), &access).unwrap();
        session.execute(&detach, &[]).unwrap();
        session.attach_ducklake(&catalog(made), &access).unwrap();
        session.execute(&detach, &[]).unwrap();
        let error = session.attach_ducklake(&catalog(!made), &access);
        let error = error.unwrap_err();
        assert!(
            matches!(&error, PortError::OtherEncryption { encrypted, .. } if *encrypted == made),
            "{made}: {error}"
        );
        assert!(
            session.execute(&detach, &[]).is_err(),
            "{made}: it is attached"
        );
    }
}
