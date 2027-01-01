//! The source impact `mergus plan` shows per source table (MG-REQ-0432): the estimated rows
//! to read, the index used when known, the window and the load budget.

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeMap;

use mergus_ports::{PortError, SqlText, SqlValue, sql};
use mergus_project::Source;

use crate::care::{Budget, Load, SourceCare};
use crate::engine::{AttachedSource, DatabaseEngine};
use crate::index::{Index, SCHEMA, integer_at, schema_indexes, text_at};
use crate::table::{DeclaredTable, declared_tables};
use crate::window::Window;

/// The PostgreSQL query of the row estimate of every table of the server; `-1` when never
/// analyzed.
pub const PG_ESTIMATES: SqlText = sql!(
    "SELECT n.nspname::text AS schema_name, c.relname::text AS table_name, \
     c.reltuples::bigint AS estimate \
     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
     WHERE c.relkind IN ('r', 'p')"
);

/// The DuckDB query of the row estimates of every table of one PostgreSQL schema, read once
/// per source from the answer of [`PG_ESTIMATES`], with the parameters alias,
/// [`PG_ESTIMATES`] and schema.
pub const SCHEMA_ESTIMATES: SqlText = sql!(
    "SELECT table_name, estimate FROM postgres_query(?, ?) \
     WHERE schema_name = ?"
);

/// The row estimates of every table of one schema of an attached DuckDB file.
const DUCKDB_ESTIMATES: SqlText = sql!(
    "SELECT table_name, CAST(estimated_size AS BIGINT) \
     FROM duckdb_tables() WHERE database_name = ? AND schema_name = ?"
);

/// The schema of the tables of a DuckDB file.
const DUCKDB_SCHEMA: &str = "main";

/// What reading one source table costs the source (MG-REQ-0432).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableImpact {
    /// The source name.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// The rows the source estimates the table holds, the most a read reads, shown as
    /// "up to N" (MG-REQ-0432.1); `None` when unknown.
    pub estimated_rows: Option<u64>,
    /// The index the read uses: one that starts with the incremental column of an
    /// incremental table, or with the key of a table read in chunks; `None` when unknown.
    pub index: Option<String>,
    /// The source's window.
    pub window: Option<Window>,
    /// The source's load.
    pub load: Load,
    /// The source's budget.
    pub budget: Budget,
}

impl Told for TableImpact {
    fn text(&self) -> Text {
        let unknown = || text!("source-impact-unknown-value");
        let rows = self.estimated_rows;
        let rows = rows.map_or_else(unknown, |rows| text!("source-impact-rows", rows));
        let index = self.index.as_deref();
        let index = index.map_or_else(unknown, Text::verbatim);
        let window = self.window.map_or_else(
            || text!("source-impact-no-window"),
            |window| Text::verbatim(window.to_string()),
        );
        text!(
            "source-impact",
            source_name = &self.source_name,
            table = &self.table,
            rows,
            index,
            window,
            load = self.load.to_string(),
            connections = self.budget.connections,
            chunk_rows = self.budget.chunk_rows.get(),
            pause = self.budget.pause.as_millis().to_string()
        )
    }
}

displayed!(TableImpact);

/// The impact of reading every table `source` declares, in the order of their names. The
/// estimates and indexes are read from `attached` when it is given, once for the whole
/// source; without it they are unknown.
///
/// # Errors
///
/// Fails with the [`PortError`] of a query that fails.
pub fn source_impact(
    attached: Option<&mut AttachedSource>,
    source: &Source,
    care: &SourceCare,
) -> Result<Vec<TableImpact>, PortError> {
    let (estimates, indexes) = match attached {
        Some(attached) => catalog(attached)?,
        None => (BTreeMap::new(), BTreeMap::new()),
    };
    let impacts = declared_tables(source)
        .into_iter()
        .map(|table| TableImpact {
            source_name: source.name.clone(),
            estimated_rows: estimates.get(&table.name).copied(),
            index: used_index(indexes.get(&table.name), &table),
            table: table.name,
            window: care.window,
            load: care.load,
            budget: care.budget(),
        })
        .collect();
    Ok(impacts)
}

/// The estimates of the source, by table, and its indexes, by table: two queries for
/// PostgreSQL, one for a DuckDB file, whose indexes are not read.
type Catalog = (BTreeMap<String, u64>, BTreeMap<String, Vec<Index>>);

/// The rows that the source of `attached` estimates `table` holds; `None` when it does not say.
///
/// # Errors
///
/// Fails with the [`PortError`] of the query.
pub fn estimated_rows(
    attached: &mut AttachedSource,
    table: &DeclaredTable,
) -> Result<Option<u64>, PortError> {
    Ok(estimates(attached)?.remove(&table.name))
}

/// The estimates of the source of `attached`, by table.
fn estimates(attached: &mut AttachedSource) -> Result<BTreeMap<String, u64>, PortError> {
    let alias = SqlValue::Text(attached.alias.clone());
    let (sql, params) = match attached.identity.engine {
        DatabaseEngine::PostgreSql => (
            SCHEMA_ESTIMATES,
            vec![
                alias,
                SqlValue::Text(PG_ESTIMATES.into()),
                SqlValue::Text(SCHEMA.to_owned()),
            ],
        ),
        DatabaseEngine::DuckDb => (
            DUCKDB_ESTIMATES,
            vec![alias, SqlValue::Text(DUCKDB_SCHEMA.to_owned())],
        ),
    };
    let mut estimates = BTreeMap::new();
    for batch in &attached.connection.query_arrow(&sql, &params)? {
        for row in 0..batch.num_rows() {
            let table = text_at(batch, 0, row);
            let rows = integer_at(batch, 1, row).and_then(|rows| u64::try_from(rows).ok());
            if let (Some(table), Some(rows)) = (table, rows) {
                estimates.insert(table, rows);
            }
        }
    }
    Ok(estimates)
}

/// Reads the [`Catalog`] of `attached`.
fn catalog(attached: &mut AttachedSource) -> Result<Catalog, PortError> {
    let estimates = estimates(attached)?;
    let indexes = if attached.identity.engine == DatabaseEngine::PostgreSql {
        schema_indexes(attached)?
    } else {
        BTreeMap::new()
    };
    Ok((estimates, indexes))
}

/// The index a read of `table` uses: one led by its incremental column, or by its key.
fn used_index(indexes: Option<&Vec<Index>>, table: &DeclaredTable) -> Option<String> {
    let columns = match &table.incremental {
        Some(column) => vec![column.clone()],
        None => table.key.clone(),
    };
    if columns.is_empty() {
        return None;
    }
    indexes?
        .iter()
        .find(|index| index.starts_with(&columns))
        .map(|index| index.name.clone())
}
