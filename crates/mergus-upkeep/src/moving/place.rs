//! One side of a move: a catalog and its operations, both in SQLite files or both in schemas of
//! one PostgreSQL database.

use std::path::{Path, PathBuf};

use mergus_contracts::text;
use mergus_load::SqlCatalog;
use mergus_ops::OpsSettings;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Extension, FileSystem, PortError, SqlText,
    SqlValue, message, quote_literal, quote_qualified, sql, verified_connection,
};

use super::query::{asked, texts};
use super::{MoveError, failed, schema};

/// The schema of the catalog in PostgreSQL (MG-REQ-0532.3).
pub(super) const STORE: &str = "warehouse";

/// The schema of operations in PostgreSQL (MG-REQ-0532.3).
pub(super) const OPERATIONS: &str = "operations";

/// The tables of operations whose rows are counted for the person.
pub(super) const TABLES_OF: [&str; 5] = ["runs", "loads", "journal", "reports", "audit_log"];

/// The end of the name of the file beside a catalog in SQLite that says that it is a copy that no
/// project uses yet (MG-REQ-0535.3).
const UNUSED: &str = "moving";

/// The PostgreSQL database, attached to look at its schemas.
const SERVER: &str = "server";

/// A catalog and its operations.
#[derive(Clone)]
pub struct Side {
    /// The catalog of the store.
    pub store: SqlCatalog,
    /// Operations.
    pub operations: OpsSettings,
}

/// The tables of one of them, attached as they are, without DuckLake.
pub(super) struct Part {
    pub(super) database: String,
    pub(super) schema: String,
    /// What an error names it.
    pub(super) shown: &'static str,
}

impl Part {
    /// `table`, quoted.
    pub(super) fn table(&self, table: &str) -> SqlText {
        quote_qualified(&[self.database.as_str(), self.schema.as_str(), table])
    }

    /// The names of its tables, sorted.
    pub(super) fn tables(
        &self,
        session: &mut dyn DatabaseConnection,
    ) -> Result<Vec<String>, MoveError> {
        let query = sql!(
            "SELECT table_name FROM duckdb_tables() \
             WHERE database_name = ? AND schema_name = ? ORDER BY table_name"
        );
        texts(session, &query, &[&self.database, &self.schema])
    }
}

impl Side {
    /// The connection of PostgreSQL, verified; `None` in SQLite.
    pub(super) fn connection(&self) -> Result<Option<String>, MoveError> {
        self.store
            .catalog
            .postgres()
            .map(verified_connection)
            .transpose()
            .map_err(failed(text!("upkeep-move-to-connect")))
    }

    /// `error` without the connection it may hold.
    pub(super) fn hidden(&self, error: PortError) -> PortError {
        match error {
            error @ (PortError::Contended { .. }
            | PortError::UnverifiedTls { .. }
            | PortError::OtherEncryption { .. }) => error,
            _ if self.store.catalog.postgres().is_some() => {
                PortError::Failed(message!("upkeep-not-connected", place = &self.store.name))
            }
            error => error,
        }
    }

    /// Attaches its catalog and its operations to `session`, under names that begin with `name`.
    /// A project that never ran has no operations.
    pub(super) fn attach(
        &self,
        session: &mut dyn DatabaseConnection,
        files: &dyn FileSystem,
        (name, read_only): (&'static str, bool),
    ) -> Result<(Part, Option<Part>), MoveError> {
        let connection = self.connection()?;
        let mut one = |place: String, of: &'static str, extension| {
            attach_part(session, (name, of), (extension, read_only), place)
                .map_err(|error| self.hidden(error))
                .map_err(failed(text!("upkeep-move-to-connect")))
        };
        if let Some(connection) = connection {
            let store = one(connection.clone(), STORE, Extension::Postgres)?;
            let operations = one(connection, OPERATIONS, Extension::Postgres)?;
            return Ok((store, Some(operations)));
        }
        let file = self.store.catalog.sqlite().unwrap_or_default().to_owned();
        let store = one(file, STORE, Extension::Sqlite)?;
        let operations = match self.operations.place.file() {
            Some(file) if files.exists(file).unwrap_or(true) => {
                let place = file.display().to_string();
                Some(one(place, OPERATIONS, Extension::Sqlite)?)
            }
            _ => None,
        };
        Ok((store, operations))
    }

    /// Whether its catalog is a SQLite file that no command made yet.
    pub(super) fn has_no_store(&self, files: &dyn FileSystem) -> bool {
        let file = self.store.catalog.sqlite().map(Path::new);
        file.is_some_and(|file| !files.exists(file).unwrap_or(true))
    }

    /// The files of a side in SQLite.
    pub(super) fn sqlite_files(&self) -> Vec<PathBuf> {
        let store = self.store.catalog.sqlite().map(PathBuf::from);
        let operations = self.operations.place.file().map(Path::to_path_buf);
        store.into_iter().chain(operations).collect()
    }

    /// Checks that a move can write here (MG-REQ-0535.1).
    pub(super) fn usable(&self, database: &dyn Database) -> Result<(), MoveError> {
        if self.connection()?.is_none() {
            return Ok(());
        }
        let mut server = self.server(database)?;
        let may = sql!("SELECT has_database_privilege(current_database(), 'CREATE')::int::bigint");
        if asked(server.as_mut(), &may)? == 1 {
            Ok(())
        } else {
            Err(MoveError::MayNotCreate {
                place: self.store.name.clone(),
            })
        }
    }

    /// Checks that no store but the copy `mark` of a stopped move is here (MG-REQ-0535.1).
    pub(super) fn empty(
        &self,
        database: &dyn Database,
        files: &dyn FileSystem,
        mark: &str,
    ) -> Result<(), MoveError> {
        let mut held = false;
        if self.connection()?.is_some() {
            let mut server = self.server(database)?;
            for name in [STORE, OPERATIONS] {
                let of = quote_literal(name);
                let mark = quote_literal(mark);
                let tables = sql!(
                    "SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                     WHERE n.nspname = {of} \
                     AND coalesce(obj_description(n.oid, 'pg_namespace'), '') <> {mark}",
                    of,
                    mark
                );
                held |= asked(server.as_mut(), &tables)? > 0;
            }
        } else if !self.is_marked(files)? {
            for file in self.sqlite_files() {
                let exists = files.exists(&file);
                held |= exists.map_err(failed(text!("upkeep-move-to-make")))?;
            }
        }
        if held {
            return Err(MoveError::NotEmpty {
                place: self.store.name.clone(),
            });
        }
        Ok(())
    }

    /// The file that says that the SQLite files are a copy that no project uses yet.
    pub(super) fn marker(&self) -> Option<PathBuf> {
        let file = Path::new(self.store.catalog.sqlite()?);
        Some(file.with_extension(UNUSED))
    }

    fn is_marked(&self, files: &dyn FileSystem) -> Result<bool, MoveError> {
        let Some(marker) = self.marker() else {
            return Ok(false);
        };
        files
            .exists(&marker)
            .map_err(failed(text!("upkeep-move-to-make")))
    }

    /// A session with the PostgreSQL database of this side.
    pub(super) fn server(
        &self,
        database: &dyn Database,
    ) -> Result<Box<dyn DatabaseConnection>, MoveError> {
        let doing = || text!("upkeep-move-to-connect");
        let connection = self.connection()?.unwrap_or_default();
        let alias = schema(SERVER);
        let opened = database
            .connect(&DatabaseLocation::InMemory)
            .and_then(|mut session| {
                session.load_extension(Extension::Postgres)?;
                session.execute(
                    &sql!("ATTACH ? AS {alias} (TYPE postgres)", alias),
                    &[SqlValue::Text(connection)],
                )?;
                Ok(session)
            });
        opened
            .map_err(|error| self.hidden(error))
            .map_err(failed(doing()))
    }
}

/// Attaches the tables of `of` at `place`, a database of the kind of `extension`, as
/// `<name>_<of>`.
fn attach_part(
    session: &mut dyn DatabaseConnection,
    (name, of): (&str, &'static str),
    (extension, read_only): (Extension, bool),
    place: String,
) -> Result<Part, PortError> {
    let database = format!("{name}_{of}");
    let alias = schema(&database);
    let (kind, tables) = match extension {
        Extension::Postgres => (sql!("postgres"), of),
        _ => (sql!("sqlite"), "main"),
    };
    let access = if read_only {
        sql!(", READ_ONLY")
    } else {
        sql!("")
    };
    session.load_extension(extension)?;
    session.execute(
        &sql!(
            "ATTACH ? AS {alias} (TYPE {kind}{access})",
            alias,
            kind,
            access
        ),
        &[SqlValue::Text(place)],
    )?;
    Ok(Part {
        database,
        schema: tables.to_owned(),
        shown: of,
    })
}
