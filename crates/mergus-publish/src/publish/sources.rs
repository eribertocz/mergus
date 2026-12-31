//! The session of the integrity checks: each source name reads the version of its table that
//! the manifest being built pins (MG-REQ-0234.3).

use std::collections::BTreeSet;

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::qualified_table;
use mergus_ports::{
    DatabaseConnection, PortError, SqlText, SqlValue, message, quote_identifier, quote_literal, sql,
};

/// The prefix of the session variable that holds the pinned version of each table.
const PIN_VARIABLE: &str = "mergus_pin_";

/// The schema of a database that a name without one reads.
const MAIN: &str = "main";

/// A table of a store, and the version it is read at (MG-REQ-0249).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedTable {
    /// The logical name of the table.
    pub name: String,
    /// The physical table the store reads.
    pub table: String,
    /// The version it is read at.
    pub version: VersionRef,
    /// Where its rows are, quoted, when `version` is [`VersionRef::next`] and it writes them;
    /// `None` reads the table as it is now, which that version leaves as it is.
    pub staged: Option<SqlText>,
}

/// Makes each table of `tables` readable on `connection` by its logical `name`, at its pinned
/// `version`, from the DuckLake catalog attached as `alias` (MG-REQ-0234.3, MG-REQ-0249): a
/// view over the physical table at that snapshot, whose version is a bound session variable,
/// named after `alias` so that the views of two catalogs stay apart. At [`VersionRef::next`], the
/// version that the publication is about to commit, it is a view over what that commit holds
/// (MG-REQ-0906.1). The SQL and the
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
        let physical = qualified_table(alias, &table.table);
        if table.version.is_next() {
            let view = place_of(connection, &table.name)?;
            let rows = table.staged.clone().unwrap_or(physical);
            let create = sql!(
                "CREATE OR REPLACE {view} AS SELECT * FROM {rows}",
                view,
                rows
            );
            connection.execute(&create, &[])?;
            continue;
        }
        let snapshot: i64 = table.version.as_str().parse().map_err(|_| {
            PortError::Failed(message!(
                "publish-pin-not-a-snapshot",
                version = table.version.as_str(),
                table = &table.name
            ))
        })?;
        let variable = format!("{PIN_VARIABLE}{alias}_{index}");
        let name = quote_identifier(&variable);
        let set = sql!("SET VARIABLE {name} = ?", name);
        connection.execute(&set, &[SqlValue::Integer(snapshot)])?;
        let view = place_of(connection, &table.name)?;
        let pinned = quote_literal(&variable);
        let create = sql!(
            "CREATE OR REPLACE {view} AS SELECT * FROM {physical} \
             AT (VERSION => getvariable({pinned}))",
            view,
            physical,
            pinned
        );
        connection.execute(&create, &[])?;
    }
    Ok(())
}

/// Takes the databases of [`pin_sources`] off `connection`, so that a name of `gold` is again one of
/// the store alone.
///
/// # Errors
///
/// Fails with the connection's error when one cannot be detached.
pub(crate) fn unpin_sources<'n>(
    connection: &mut dyn DatabaseConnection,
    names: impl Iterator<Item = &'n str>,
) -> Result<(), PortError> {
    let parts = names.filter_map(relation_parts);
    let databases: BTreeSet<String> = parts
        .filter(|parts| parts.len() > 1)
        .filter_map(|parts| parts.into_iter().next())
        .collect();
    for database in databases {
        let database = quote_identifier(&database);
        let detach = sql!("DETACH DATABASE IF EXISTS {database}", database);
        connection.execute(&detach, &[])?;
    }
    Ok(())
}

/// The view, as `CREATE` names it, that a query naming each part of `source` reads; the
/// database and the schema it is in are created when they are missing.
fn place_of(connection: &mut dyn DatabaseConnection, source: &str) -> Result<SqlText, PortError> {
    let parts = relation_parts(source).unwrap_or_default();
    let (database, schema, table) = match parts.as_slice() {
        [table] => return Ok(sql!("TEMP VIEW {table}", table = quote_identifier(table))),
        [database, table] => (database, MAIN, table),
        [database, schema, table] => (database, schema.as_str(), table),
        _ => {
            return Err(PortError::Failed(message!(
                "publish-not-three-parts",
                source
            )));
        }
    };
    let database = quote_identifier(database);
    let attach = sql!("ATTACH IF NOT EXISTS ':memory:' AS {database}", database);
    connection.execute(&attach, &[])?;
    let schema = sql!(
        "{database}.{name}",
        database,
        name = quote_identifier(schema)
    );
    let create = sql!("CREATE SCHEMA IF NOT EXISTS {schema}", schema);
    connection.execute(&create, &[])?;
    Ok(sql!(
        "VIEW {schema}.{table}",
        schema,
        table = quote_identifier(table)
    ))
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

#[cfg(test)]
mod tests {
    use mergus_ports::{Database, DatabaseLocation};
    use mergus_sim::{DatabaseFaults, SimDatabase};

    use super::{relation_parts, unpin_sources};

    /// A name of one part is in no database of its own.
    #[test]
    fn mg_req_0234_3_only_the_databases_of_the_names_are_taken_off() {
        let database = SimDatabase::new(1, DatabaseFaults::default());
        let detach = "DETACH DATABASE IF EXISTS \"gold\"";
        database.record_execute(detach, Vec::new(), 0);
        let names = ["orders", "gold.sales.orders", "gold.sales.lines"];
        let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
        unpin_sources(connection.as_mut(), names.into_iter()).unwrap();
        assert_eq!(database.executed(), [(detach.to_owned(), Vec::new())]);
    }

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
