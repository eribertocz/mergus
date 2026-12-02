//! The session of the integrity checks: each source name reads the version of its table that
//! the manifest being built pins (MG-REQ-0234.3).

use mergus_catalog::PinnedTable;
use mergus_ports::{DatabaseConnection, PortError, SqlValue};

/// The prefix of the session variable that holds the pinned version of each table.
const PIN_VARIABLE: &str = "mergus_pin_";

/// Makes each table of `tables` readable on `connection` by its logical `name`, at its pinned
/// `version`, from the DuckLake catalog attached as `alias` (MG-REQ-0234.3, MG-REQ-0249): a
/// temporary view over the physical table at that snapshot, whose version is a bound session
/// variable. The SQL and the parameters of the checks are not changed.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when a version is not a DuckLake snapshot number, and
/// with the connection's error when a view cannot be created.
pub fn pin_sources(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    tables: &[PinnedTable],
) -> Result<(), PortError> {
    for (index, table) in tables.iter().enumerate() {
        let snapshot: i64 = table.version.as_str().parse().map_err(|_| {
            PortError::Failed(format!(
                "the pinned version `{}` of `{}` is not a DuckLake snapshot",
                table.version.as_str(),
                table.name
            ))
        })?;
        let variable = format!("{PIN_VARIABLE}{index}");
        let name = quote_identifier(&variable);
        // sql: identifiers quoted by quote_identifier
        let set = format!("SET VARIABLE {name} = ?");
        connection.execute(&set, &[SqlValue::Integer(snapshot)])?;
        let view = quote_identifier(&table.name);
        let catalog = quote_identifier(alias);
        let physical = quote_identifier(&table.table);
        let pinned = quote_literal(&variable);
        let create = format!(
            // sql: identifiers quoted by quote_identifier, the variable name by quote_literal
            "CREATE OR REPLACE TEMP VIEW {view} AS SELECT * FROM {catalog}.{physical} \
             AT (VERSION => getvariable({pinned}))"
        );
        connection.execute(&create, &[])?;
    }
    Ok(())
}

/// `text` as a DuckDB string literal.
fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// `identifier` as a DuckDB quoted identifier.
fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}
