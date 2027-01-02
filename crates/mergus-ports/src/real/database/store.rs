//! The attach of a DuckLake store, in SQLite or in PostgreSQL (MG-REQ-0532).

use duckdb::types::Value;

use super::{RealConnection, failed, told};
use crate::quote::quote_identifier;
use crate::{
    DatabaseConnection, DuckLakeAccess, DuckLakeCatalog, Extension, PortError, SqlText, SqlValue,
    message, name_new_place, placed_elsewhere, sql, verified_catalog, without_credentials,
};

/// The words of a database whose other writers kept this one from writing: those of SQLite, of
/// PostgreSQL and of DuckLake.
pub(super) const MET: [&str; 6] = [
    "UNIQUE constraint failed",
    "duplicate key value violates unique constraint",
    "could not serialize access",
    "database is locked",
    "Failed to commit DuckLake transaction",
    "Transaction conflict",
];

/// The words of DuckLake's refusal to attach an unencrypted catalog with `ENCRYPTED`.
const NOT_ENCRYPTED: &str = "the database is not encrypted but we requested an encrypted database";

/// The words of the `postgres` extension for a connection that did not open, which it then repeats,
/// and for one that it cannot read, of which it repeats a part.
const NOT_OPENED: &str = "Unable to connect to Postgres";
const NOT_READ: &str = "Failed to parse connection string";

/// The words before the server of a connection that did not open, and those before why it did not,
/// which can name the user.
const SERVER: &str = "\": connection to server ";
const WHY: &str = " failed: ";

/// `detail`, a text of DuckDB, without the connection of PostgreSQL that it holds when that one did
/// not open (MG-REQ-1002).
pub(super) fn without_connection(detail: &str) -> String {
    let kind = detail.split_once(": ").map_or("", |(kind, _)| kind);
    if detail.contains(NOT_READ) {
        return format!("{kind}: {NOT_READ}");
    }
    // One whose connection is in a secret of DuckDB repeats none.
    if !detail.contains(NOT_OPENED) || detail.contains(&format!("{NOT_OPENED} at \"\"")) {
        return detail.to_owned();
    }
    // The last ones: a password can hold these words too.
    let server = detail.rfind(SERVER).map(|at| &detail[at + 1..]);
    let server = server.and_then(|server| server.split_once(WHY));
    let server = server.map_or_else(String::new, |(server, _)| format!("{server} failed"));
    format!("{kind}: {NOT_OPENED}{server}")
}

/// The failure of the `ATTACH` of `catalog`, whose verified metadata is `metadata`, that DuckDB
/// tells with `detail`. It names a PostgreSQL by its server and its database, and by nothing else.
fn not_attached(catalog: &DuckLakeCatalog, metadata: &str, detail: &str) -> PortError {
    if detail.contains(NOT_ENCRYPTED) {
        return other_encryption(catalog, false);
    }
    let Some(connection) = metadata.strip_prefix("postgres:") else {
        return placed_elsewhere(catalog, told(detail));
    };
    if [NOT_OPENED, NOT_READ]
        .iter()
        .any(|words| detail.contains(words))
    {
        return not_connected(connection);
    }
    let detail = detail.replace(connection, &without_credentials(connection));
    placed_elsewhere(catalog, told(&detail))
}

/// The failure of a PostgreSQL that did not open `connection`.
fn not_connected(connection: &str) -> PortError {
    let place = Some(without_credentials(connection)).filter(|place| !place.is_empty());
    let place = place.unwrap_or_else(|| "none".to_owned());
    PortError::Failed(message!("ports-store-not-connected", place))
}

/// What a SQLite catalog is opened with, so that readers and writers use it at once
/// (MG-REQ-0532.4): its journal apart, and the milliseconds a writer waits for another one.
const SQLITE: SqlText = sql!(", META_BUSY_TIMEOUT 60000");
const JOURNAL: SqlText = sql!(", META_JOURNAL_MODE 'WAL'");

/// The alias of the PostgreSQL database while its schema is made.
const MAKING: SqlText = sql!("mergus_making");

/// The options of the statement that attaches `catalog`, whose verified metadata is `metadata`, as
/// `access` says, and the values of the statement.
fn attach_options(
    catalog: &DuckLakeCatalog,
    access: &DuckLakeAccess,
    metadata: &str,
) -> (SqlText, Vec<Value>) {
    let mut params = vec![
        Value::Text(format!("ducklake:{metadata}")),
        Value::Text(catalog.data_path.clone()),
    ];
    let mut options = catalog.placed();
    options.push(&sql!(", DATA_INLINING_ROW_LIMIT 0"));
    if catalog.sqlite().is_some() {
        options.push(&SQLITE);
        if !access.read_only {
            options.push(&JOURNAL);
        }
    }
    if catalog.postgres().is_some() {
        options.push(&sql!(", META_SCHEMA ?"));
        params.push(Value::Text(catalog.schema().to_owned()));
    }
    if catalog.encrypted {
        options.push(&sql!(", ENCRYPTED"));
    }
    if access.read_only {
        options.push(&sql!(", READ_ONLY"));
    }
    if let Some(snapshot) = access.snapshot {
        options.push(&sql!(", SNAPSHOT_VERSION ?"));
        params.push(Value::BigInt(snapshot));
    }
    (options, params)
}

impl RealConnection {
    /// Attaches `catalog` as `access` says, as [`DatabaseConnection::attach_ducklake`] promises.
    pub(super) fn attach_store(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        let metadata = verified_catalog(&catalog.metadata)?;
        self.load_store(catalog)?;
        if !access.read_only {
            self.make_schema(catalog, &metadata)?;
        }
        let alias = quote_identifier(&catalog.alias);
        let (options, params) = attach_options(catalog, access, &metadata);
        let attach = sql!("ATTACH ? AS {alias} ({options})", alias, options);
        self.connection
            .execute(attach.as_str(), duckdb::params_from_iter(params))
            .map_err(|error| not_attached(catalog, &metadata, &error.to_string()))?;
        let settled = self.same_encryption(catalog).and_then(|()| {
            if access.read_only {
                Ok(())
            } else {
                name_new_place(self, &crate::real::RealFileSystem, catalog)
            }
        });
        if settled.is_err() {
            // Its own error is the one to report.
            let _ = self.execute(&sql!("DETACH {alias}", alias), &[]);
        }
        settled
    }

    /// Loads the extensions that `catalog` needs.
    fn load_store(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        if catalog.encrypted {
            self.load_extension(Extension::Httpfs)?;
        }
        if catalog.sqlite().is_some() {
            self.load_extension(Extension::Sqlite)?;
        }
        if catalog.postgres().is_some() {
            self.load_extension(Extension::Postgres)?;
        }
        self.load_extension(Extension::DuckLake)
    }

    /// Makes the schema of a PostgreSQL catalog when the database lacks it, which DuckLake
    /// does not (MG-REQ-0532.3).
    fn make_schema(&mut self, catalog: &DuckLakeCatalog, metadata: &str) -> Result<(), PortError> {
        let Some(connection) = metadata.strip_prefix("postgres:") else {
            return Ok(());
        };
        let attach = sql!("ATTACH ? AS {alias} (TYPE postgres)", alias = MAKING);
        self.execute(&attach, &[SqlValue::Text(connection.to_owned())])
            .map_err(|_| not_connected(connection))?;
        let schema = quote_identifier(catalog.schema());
        let create = sql!(
            "CREATE SCHEMA IF NOT EXISTS {alias}.{schema}",
            alias = MAKING,
            schema
        );
        // Two commands that make it at once: the second one finds it made.
        let made = self
            .execute(&create, &[])
            .or_else(|_| self.execute(&create, &[]));
        self.execute(&sql!("DETACH {alias}", alias = MAKING), &[])?;
        made.map(|_| ())
    }

    /// Checks that `catalog`, attached, is encrypted when the project says so, and only then
    /// (MG-REQ-0543.3): DuckLake goes on with an encrypted one that it was not told of.
    fn same_encryption(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        let tables = catalog.tables();
        let query = sql!(
            "SELECT count(*) FROM {tables}.ducklake_metadata \
             WHERE key = 'encrypted' AND value = 'true'",
            tables
        );
        let found: i64 = self
            .connection
            .query_row(query.as_str(), [], |row| row.get(0))
            .map_err(failed)?;
        if (found > 0) == catalog.encrypted {
            Ok(())
        } else {
            Err(other_encryption(catalog, !catalog.encrypted))
        }
    }
}

/// The refusal of `catalog`, whose data files are encrypted when `encrypted`.
fn other_encryption(catalog: &DuckLakeCatalog, encrypted: bool) -> PortError {
    PortError::OtherEncryption {
        catalog: match catalog.postgres() {
            Some(_) => catalog.alias.clone(),
            None => catalog.sqlite().unwrap_or(&catalog.metadata).to_owned(),
        },
        encrypted,
    }
}
