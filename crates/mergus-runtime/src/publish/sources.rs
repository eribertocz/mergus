//! The session of the integrity checks: each source name reads the version of its table that
//! the manifest being built pins (MG-REQ-0234.3).

use mergus_catalog::PinnedTable;
use mergus_ports::{DatabaseConnection, PortError, SqlValue, quote_identifier};

/// The prefix of the session variable that holds the pinned version of each table.
const PIN_VARIABLE: &str = "mergus_pin_";

/// The schema of a database that a name without one reads.
const MAIN: &str = "main";

/// Makes each table of `tables` readable on `connection` by its logical `name`, at its pinned
/// `version`, from the DuckLake catalog attached as `alias` (MG-REQ-0234.3, MG-REQ-0249): a
/// view over the physical table at that snapshot, whose version is a bound session variable,
/// named after `alias` so that the views of two catalogs stay apart. The SQL and the
/// parameters of the checks are not changed.
///
/// A check names each part of a qualified name on its own: `gold.sales.orders` is the view
/// `orders` of the schema `sales` of an in-memory database `gold`, so `alias` must be the name
/// of no source. A name of one part is a temporary view.
///
/// # Errors
///
/// Fails with [`PortError::Failed`] when a version is not a DuckLake snapshot number or a name
/// is not one of one to three parts, and with the connection's error when a view cannot be
/// created.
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
        let variable = format!("{PIN_VARIABLE}{alias}_{index}");
        let name = quote_identifier(&variable);
        // sql: identifiers quoted by quote_identifier
        let set = format!("SET VARIABLE {name} = ?");
        connection.execute(&set, &[SqlValue::Integer(snapshot)])?;
        let view = place_of(connection, &table.name)?;
        let catalog = quote_identifier(alias);
        let physical = quote_identifier(&table.table);
        let pinned = quote_literal(&variable);
        let create = format!(
            // sql: identifiers quoted by quote_identifier, the variable name by quote_literal
            "CREATE OR REPLACE {view} AS SELECT * FROM {catalog}.{physical} \
             AT (VERSION => getvariable({pinned}))"
        );
        connection.execute(&create, &[])?;
    }
    Ok(())
}

/// The view, as `CREATE` names it, that a query naming each part of `source` reads; the
/// database and the schema it is in are created when they are missing.
fn place_of(connection: &mut dyn DatabaseConnection, source: &str) -> Result<String, PortError> {
    let parts = relation_parts(source).unwrap_or_default();
    let (database, schema, table) = match parts.as_slice() {
        [table] => return Ok(["TEMP VIEW ", &quote_identifier(table)].concat()),
        [database, table] => (database, MAIN, table),
        [database, schema, table] => (database, schema.as_str(), table),
        _ => {
            let reason = format!("the source `{source}` is not a name of one to three parts");
            return Err(PortError::Failed(reason));
        }
    };
    let database = quote_identifier(database);
    // sql: identifiers quoted by quote_identifier
    let attach = format!("ATTACH IF NOT EXISTS ':memory:' AS {database}");
    connection.execute(&attach, &[])?;
    let schema = [database, quote_identifier(schema)].join(".");
    // sql: identifiers quoted by quote_identifier
    let create = format!("CREATE SCHEMA IF NOT EXISTS {schema}");
    connection.execute(&create, &[])?;
    Ok(["VIEW ", &schema, ".", &quote_identifier(table)].concat())
}

/// The parts of the qualified name `source`, read as Menura reads them (E6-4.3): separated by
/// `.`, each unquoted, without the spaces around it, or between double quotes, where `""` is
/// one quote and a dot is part of the name. `None` when it is not a qualified name.
fn relation_parts(source: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut rest = source.trim_start();
    loop {
        let (part, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted_part(quoted)?,
            None => {
                let end = rest.find('.').unwrap_or(rest.len());
                (rest[..end].trim_end().to_owned(), &rest[end..])
            }
        };
        if part.is_empty() {
            return None;
        }
        parts.push(part);
        let after = after.trim_start();
        if after.is_empty() {
            return Some(parts);
        }
        rest = after.strip_prefix('.')?.trim_start();
    }
}

/// The name that `text` starts with, up to its closing quote, and what follows that quote.
fn quoted_part(text: &str) -> Option<(String, &str)> {
    let mut part = String::new();
    let mut rest = text;
    loop {
        let (before, after) = rest.split_once('"')?;
        part.push_str(before);
        match after.strip_prefix('"') {
            Some(more) => {
                part.push('"');
                rest = more;
            }
            None => return Some((part, after)),
        }
    }
}

/// `text` as a DuckDB string literal.
fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::relation_parts;

    #[test]
    fn mg_req_0234_3_a_source_is_read_as_menura_reads_it() {
        for (source, parts) in [
            ("orders", &["orders"][..]),
            ("gold.sales.orders", &["gold", "sales", "orders"]),
            (
                " gold . big sales.orders ",
                &["gold", "big sales", "orders"],
            ),
            (r#""a.b"."say ""hi""" . c"#, &["a.b", r#"say "hi""#, "c"]),
        ] {
            assert_eq!(relation_parts(source).unwrap(), parts, "{source}");
        }
        for source in ["", "a.", ".a", "a..b", r#""a"#, r#""a"b"#, r#""""#] {
            assert_eq!(relation_parts(source), None, "{source}");
        }
    }
}
