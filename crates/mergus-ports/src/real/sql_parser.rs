//! DuckDB's SQL parser, without executing anything (MG-REQ-0193).

use std::collections::HashMap;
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

/// The most trees kept. A command reads the text of a model several times, and `dev` reads
/// new ones for as long as it runs.
const KEPT_TREES: usize = 1_024;

/// DuckDB's parser: an in-memory DuckDB with `enable_external_access = false`, opened on the
/// first call and shared by every later one. A text is parsed once: its tree is kept.
#[derive(Debug, Default)]
pub struct RealSqlParser {
    connection: Mutex<Option<Connection>>,
    trees: Mutex<HashMap<String, String>>,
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
            .prepare_cached(query.as_str())
            .and_then(|mut query| query.query_row([text], |row| row.get::<_, String>(0)))
            .map_err(failed)
    }
}

impl SqlParser for RealSqlParser {
    fn parse(&self, sql: &str) -> Result<String, PortError> {
        let trees = || self.trees.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(tree) = trees().get(sql) {
            return Ok(tree.clone());
        }
        let tree = self.serialize(&SERIALIZE, sql)?;
        let mut trees = trees();
        if trees.len() >= KEPT_TREES {
            trees.clear();
        }
        trees.insert(sql.to_owned(), tree.clone());
        Ok(tree)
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

#[cfg(test)]
mod tests {
    use super::{KEPT_TREES, RealSqlParser};
    use crate::SqlParser;

    /// A text read again is not parsed again, and the trees kept are bounded.
    #[test]
    fn mg_req_0109_a_text_is_parsed_once() {
        let parser = RealSqlParser::new();
        let tree = parser.parse("SELECT 1 AS a").unwrap();
        assert!(tree.contains("\"a\""), "{tree}");
        assert_ne!(parser.parse("SELECT 1 AS b").unwrap(), tree);
        // Without its DuckDB, the parser can only give what it kept.
        let connection = parser.connection.lock().unwrap().take();
        assert_eq!(parser.parse("SELECT 1 AS a").unwrap(), tree);
        assert!(parser.connection.lock().unwrap().is_none());
        *parser.connection.lock().unwrap() = connection;
        let kept = || parser.trees.lock().unwrap().len();
        for spaces in kept()..KEPT_TREES {
            parser.parse(&" ".repeat(spaces)).unwrap();
        }
        assert_eq!(kept(), KEPT_TREES);
        parser.parse("SELECT 1 AS c").unwrap();
        assert_eq!(kept(), 1);
    }
}
