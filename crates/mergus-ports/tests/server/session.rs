//! A connection to DuckDB that attaches the schemas of a [`Server`].

use std::path::{Path, PathBuf};

use arrow::record_batch::RecordBatch;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{
    CancelToken, DatabaseConnection, DuckLakeAccess, DuckLakeCatalog, Extension, FileSystem as _,
    LoadedExtension, PortError, ResultColumn, SessionLock, SqlText, SqlValue, quote_identifier,
    sql,
};

use super::{CONNECTION, Server, failed};

/// The schema of a catalog, and the prefix of the name DuckLake attaches it by.
const STORE: &str = "warehouse";
const METADATA: &str = "\"__ducklake_metadata_";

/// A schema of the server attached under a name.
struct Attached {
    alias: String,
    schema: String,
    is_read_only: bool,
}

/// Whether the file of a schema was made.
fn is_there(file: &Path) -> bool {
    RealFileSystem.exists(file).unwrap_or(false)
}

pub(super) struct Session {
    server: Server,
    inner: Box<dyn DatabaseConnection>,
    attached: Vec<Attached>,
    locks: Vec<String>,
}

impl Drop for Session {
    fn drop(&mut self) {
        for key in self.locks.drain(..) {
            self.server.state().free(&key);
        }
    }
}

impl Session {
    pub(super) fn new(server: Server, inner: Box<dyn DatabaseConnection>) -> Self {
        let (attached, locks) = (Vec::new(), Vec::new());
        Self {
            server,
            inner,
            attached,
            locks,
        }
    }

    /// Attaches the server as `sql` says. A name says the schema that is read under it.
    fn attach(&mut self, sql: &str, connection: &str) -> Result<usize, PortError> {
        if self.server.state().is_down || !connection.starts_with(CONNECTION) {
            // As the real port, which tells no connection.
            return Err(failed("Unable to connect to Postgres"));
        }
        let alias = sql.split(' ').nth(3).unwrap_or_default().replace('"', "");
        let schema = alias.rsplit('_').next().unwrap_or_default().to_owned();
        let is_read_only = sql.contains("READ_ONLY");
        let attached = Attached {
            alias,
            schema,
            is_read_only,
        };
        self.attach_schema(&attached)?;
        self.attached.push(attached);
        Ok(0)
    }

    /// Attaches the file of a schema, or an empty database when the server lacks it.
    fn attach_schema(&mut self, attached: &Attached) -> Result<(), PortError> {
        let file = self.server.file(&attached.schema);
        let is_made = file.as_ref().is_some_and(|file| is_there(file));
        let is_read_only = attached.is_read_only && is_made;
        let place = match file {
            Some(file) if is_made || !attached.is_read_only => file.display().to_string(),
            _ => ":memory:".to_owned(),
        };
        let alias = quote_identifier(&attached.alias);
        let statement = if is_read_only {
            sql!("ATTACH ? AS {alias} (TYPE sqlite, READ_ONLY)", alias)
        } else {
            sql!("ATTACH ? AS {alias} (TYPE sqlite)", alias)
        };
        self.inner.load_extension(Extension::Sqlite)?;
        self.inner
            .execute(&statement, &[SqlValue::Text(place)])
            .map(|_| ())
    }

    /// Attaches again what was attached, with the schemas made since.
    fn look_again(&mut self) -> Result<usize, PortError> {
        for attached in std::mem::take(&mut self.attached) {
            let alias = quote_identifier(&attached.alias);
            self.inner.execute(&sql!("DETACH {alias}", alias), &[])?;
            self.attach_schema(&attached)?;
            self.attached.push(attached);
        }
        Ok(0)
    }

    /// `sql` and `params` for the files of the schemas, whose tables SQLite has in `main`.
    fn there(&self, sql: &SqlText, params: &[SqlValue]) -> (SqlText, Vec<SqlValue>) {
        let mut text = sql.as_str().to_owned();
        for Attached { alias, schema, .. } in &self.attached {
            let name = format!("\"{alias}\".\"{schema}\"");
            text = text.replace(&name, &format!("\"{alias}\".\"main\""));
        }
        if text.contains(METADATA) {
            text = text.replace(&format!("\".\"{STORE}\""), "\".\"main\"");
        }
        text = text.replace("postgres_query('operations'", "sqlite_query('operations'");
        text = text.replace("FROM operations.", "FROM ");
        let mut params = params.to_vec();
        if text.contains("schema_name = ?")
            && let [SqlValue::Text(database), schema, ..] = params.as_mut_slice()
            && self.attached.iter().any(|known| known.alias == *database)
        {
            *schema = SqlValue::Text("main".to_owned());
        }
        (SqlText::external(text), params)
    }

    /// `catalog`, in the file of its schema.
    fn catalog(&self, catalog: &DuckLakeCatalog, make: bool) -> Result<DuckLakeCatalog, PortError> {
        let Some(connection) = catalog.postgres() else {
            return Ok(catalog.clone());
        };
        if self.server.state().is_down || !connection.starts_with(CONNECTION) {
            return Err(failed("the store is not connected"));
        }
        if make {
            self.server.allow("CREATE SCHEMA")?;
            self.server.make_missing(STORE);
        }
        let file = self
            .server
            .file(STORE)
            .filter(|file| make || is_there(file));
        let file = file.ok_or_else(|| failed("there is no store"))?;
        Ok(DuckLakeCatalog {
            metadata: format!("sqlite:{}", file.display()),
            ..catalog.clone()
        })
    }

    /// The rows of the query `asked`, which the server runs itself.
    fn answer(&mut self, asked: &str) -> Result<Vec<RecordBatch>, PortError> {
        self.server.allow(asked)?;
        let texts: Vec<String> = asked
            .split('\'')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        let named = texts.first().cloned().unwrap_or_default();
        if asked.contains("advisory_xact_lock") {
            let is_alone = !asked.contains("lock_shared");
            let is_taken = self.server.state().lock(&named, is_alone);
            if is_taken {
                self.locks.push(named);
            }
            let taken = sql!("SELECT ? = 1 AS taken");
            return self
                .inner
                .query_arrow(&taken, &[SqlValue::Integer(is_taken.into())]);
        }
        if asked.contains("before\\_%") || asked.contains("CAST(nspname AS text)") {
            let is_sized = !asked.contains("CAST(nspname");
            let names = self.server.schemas().into_iter();
            let names = names.filter(|name| !is_sized || name.contains("_before_"));
            let lines = names.map(|name| {
                if is_sized {
                    format!("{name}\n8192")
                } else {
                    name
                }
            });
            let lines = lines.map(SqlValue::Text).collect();
            let unnested = sql!("SELECT unnest(CAST(? AS VARCHAR[]))");
            return self.inner.query_arrow(&unnested, &[SqlValue::List(lines)]);
        }
        let count = if asked.contains("has_database_privilege") {
            !self.server.state().is_read_only
        } else if asked.contains("obj_description") {
            let is_there = self.server.schemas().contains(&named);
            is_there && self.server.comment(&named).as_ref() == texts.last()
        } else if asked.contains("pg_depend") {
            // The first text is the kind of what holds it.
            self.server.holds(texts.last().map_or("", String::as_str))?
        } else {
            self.server.schemas().contains(&named)
        };
        let number = sql!("SELECT CAST(? AS BIGINT)");
        self.inner
            .query_arrow(&number, &[SqlValue::Integer(count.into())])
    }

    /// Runs `statement` of schemas in the server.
    fn run(&mut self, statement: &str) -> Result<usize, PortError> {
        self.server.allow(statement)?;
        let words: Vec<String> = statement
            .split(' ')
            .map(|word| word.replace('"', ""))
            .collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["CREATE", "SCHEMA", .., name] => self.server.make_missing(name),
            ["DROP", "SCHEMA", "IF", "EXISTS", name, how] => {
                if *how == "RESTRICT" && self.server.holds(name)? {
                    return Err(failed("other objects depend on it"));
                }
                let mut state = self.server.state();
                state.schemas.remove(*name);
                state.held.remove(*name);
            }
            ["COMMENT", "ON", "SCHEMA", name, "IS", ..] => {
                let comment = statement.split('\'').nth(1).map(str::to_owned);
                let mut state = self.server.state();
                let schema = state.schemas.get_mut(*name);
                schema.ok_or_else(|| failed("no such schema"))?.comment = comment;
            }
            ["ALTER", "SCHEMA", from, "RENAME", "TO", to] => {
                let mut state = self.server.state();
                let schema = state.schemas.remove(*from);
                let schema = schema.ok_or_else(|| failed("no such schema"))?;
                state.schemas.insert((*to).to_owned(), schema);
            }
            _ => {
                return Err(failed(&format!(
                    "a statement it does not know: {statement}"
                )));
            }
        }
        Ok(0)
    }
}

impl Server {
    fn make_missing(&self, name: &str) {
        let folder: PathBuf = self.folder.clone();
        self.state().make(&folder, name);
    }
}

/// The text between the quotes of the last literal of `sql`, as it was before it was quoted.
fn literal(sql: &str) -> Option<String> {
    let (_, rest) = sql.split_once(", '")?;
    Some(rest.rsplit_once('\'')?.0.replace("''", "'"))
}

/// The statement that `sql` gives the server to run itself.
fn given(sql: &SqlText, params: &[SqlValue]) -> Option<String> {
    match params {
        [SqlValue::Text(statement)] => Some(statement.clone()),
        _ => literal(sql.as_str()),
    }
}

impl DatabaseConnection for Session {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.inner.interrupt_on(cancel);
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.inner.lock(lock)
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        let text = sql.as_str();
        self.server.allow(text)?;
        match params {
            [SqlValue::Text(connection)] if text.contains("(TYPE postgres") => {
                self.attach(text, connection)
            }
            _ if text.contains("postgres_execute(") => {
                let statement = given(sql, params).unwrap_or_default();
                self.run(&statement)
            }
            _ if text.contains("postgres_clear_cache") => self.look_again(),
            _ => {
                let (sql, params) = self.there(sql, params);
                self.inner.execute(&sql, &params)
            }
        }
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        let asked = given(sql, params).filter(|_| sql.as_str().contains("postgres_query("));
        match asked {
            Some(asked) if !asked.contains("audit_log") => self.answer(&asked),
            _ => {
                self.server.allow(sql.as_str())?;
                let (sql, params) = self.there(sql, params);
                self.inner.query_arrow(&sql, &params)
            }
        }
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        let (sql, params) = self.there(sql, params);
        self.inner.query_arrow_each(&sql, &params, each)
    }

    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let inner = self.inner.connect_again()?;
        Ok(Box::new(Self::new(self.server.clone(), inner)))
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        let (sql, params) = self.there(sql, params);
        self.inner.describe(&sql, &params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        let catalog = self.catalog(catalog, !access.read_only)?;
        self.inner.attach_ducklake(&catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        match extension {
            Extension::Postgres => Ok(()),
            other => self.inner.load_extension(other),
        }
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}
