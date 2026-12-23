//! DuckDB's SQL parser, without executing anything (MG-REQ-0193).

use std::sync::{Mutex, PoisonError};

use duckdb::{Config, Connection};

use crate::{PortError, SqlParser, SqlText, sql};

/// The query that returns the tree of its one bound parameter. The SQL text is bound, never
/// concatenated (MG-REQ-0007), and `json_serialize_sql` only parses it.
const SERIALIZE: SqlText = sql!("SELECT json_serialize_sql(CAST(? AS VARCHAR))::VARCHAR");

/// The query that returns the tree of `SELECT <its one bound parameter>`: DuckDB joins the
/// text, the expression is bound, never concatenated by Mergus (MG-REQ-0184).
const SERIALIZE_SELECT_LIST: SqlText =
    sql!("SELECT json_serialize_sql('SELECT ' || CAST(? AS VARCHAR))::VARCHAR");

/// DuckDB's parser: an in-memory DuckDB with `enable_external_access = false`, opened on the
/// first call and shared by every later one.
#[derive(Debug, Default)]
pub struct RealSqlParser {
    connection: Mutex<Option<Connection>>,
}

impl RealSqlParser {
    /// Returns a parser; its DuckDB is opened on the first call to [`SqlParser::parse`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl RealSqlParser {
    /// Runs `query`, one of the serializing queries, with `text` bound.
    fn serialize(&self, query: &SqlText, text: &str) -> Result<String, PortError> {
        let mut connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if connection.is_none() {
            *connection = Some(open().map_err(failed)?);
        }
        let Some(connection) = connection.as_ref() else {
            return Err(PortError::Failed(
                "the SQL parser cannot read a statement: it is not open".to_owned(),
            ));
        };
        connection
            .query_row(query.as_str(), [text], |row| row.get::<_, String>(0))
            .map_err(failed)
    }
}

impl SqlParser for RealSqlParser {
    fn parse(&self, sql: &str) -> Result<String, PortError> {
        self.serialize(&SERIALIZE, sql)
    }

    fn parse_select_list(&self, expression: &str) -> Result<String, PortError> {
        self.serialize(&SERIALIZE_SELECT_LIST, expression)
    }
}

/// Opens the in-memory DuckDB of the parser, unable to reach files or the network.
fn open() -> duckdb::Result<Connection> {
    let config = Config::default()
        .enable_external_access(false)?
        .enable_autoload_extension(false)?;
    Connection::open_in_memory_with_flags(config)
}

/// Converts a DuckDB error into a [`PortError`].
fn failed(error: duckdb::Error) -> PortError {
    PortError::Failed(format!("the SQL parser cannot read a statement: {error}"))
}
