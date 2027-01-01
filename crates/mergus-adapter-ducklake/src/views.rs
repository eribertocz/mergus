//! The views that give each gold table the name of its declaration, for the readers that use no
//! manifest (MG-REQ-0544.1).

use std::collections::BTreeMap;

use arrow::array::AsArray as _;
use mergus_adapter::AdapterError;
use mergus_ports::{
    DatabaseConnection, PortError, SqlText, SqlValue, message, quote_identifier, quote_integer, sql,
};

use crate::adapter::Named;
use crate::error::port;
use crate::sql::{self as statements, parts};

/// Gives `names` in the store `alias`, inside the open transaction of `connection`, which also
/// wrote the tables `written`. A name that says it already is left as it is, so that a commit
/// that changes nothing makes no version. A name that another environment gave to a table of
/// `written` keeps the rows it had: they are what that environment published.
pub(crate) fn move_names(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    names: &[Named],
    written: &[&str],
) -> Result<(), AdapterError> {
    let views = views(connection, alias)?;
    let mut newest = None;
    for table in written {
        let is_named = names.iter().any(|named| named.physical == *table);
        let read = body(table, None);
        for name in views
            .iter()
            .filter(|(_, said)| !is_named && says(said, &read))
            .map(|(name, _)| name)
        {
            let version = match newest {
                Some(version) => version,
                None => {
                    let found = crate::snapshots::newest(connection, alias)?;
                    *newest.insert(usize::try_from(found).unwrap_or_default())
                }
            };
            replace(connection, alias, name, &body(table, Some(version)))?;
        }
    }
    for named in names.iter().filter(|named| named.name != named.physical) {
        let read = body(&named.physical, named.version);
        if let Some(said) = views
            .get(&named.name)
            .filter(|said| !reads_own(&named.name, said))
        {
            let error = message!(
                "adapter-ducklake-view-of-a-person",
                name = &named.name,
                said
            );
            return Err(port(PortError::Failed(error)));
        }
        let same = views.get(&named.name).is_some_and(|said| says(said, &read));
        // The columns of a view are those its table had when it was made.
        if !same || written.contains(&named.physical.as_str()) {
            replace(connection, alias, &named.name, &read)?;
        }
    }
    Ok(())
}

/// What a view of `physical` at `version` selects. The name of the store is not in it: each
/// reader attaches it under its own.
fn body(physical: &str, version: Option<usize>) -> SqlText {
    let (schema, table) = parts(physical);
    let (schema, table) = (quote_identifier(schema), quote_identifier(table));
    match version {
        Some(version) => {
            let version = quote_integer(version);
            sql!(
                "SELECT * FROM {schema}.{table} AT (VERSION => {version})",
                schema,
                table,
                version
            )
        }
        None => sql!("SELECT * FROM {schema}.{table}", schema, table),
    }
}

/// Whether the text `said` of a view selects `read`: DuckDB writes only the quotes a name needs.
fn says(said: &str, read: &SqlText) -> bool {
    let plain = |text: &str| text.replace('"', "");
    plain(said)
        .trim_end_matches(';')
        .ends_with(&format!(" AS {}", plain(read.as_str())))
}

/// Whether the text `said` of the view `name` reads a table that Mergus made for that name, whose
/// own name goes on with `__` and a hash: a view of a person is left as it is (MG-REQ-0532.5).
#[must_use]
pub fn reads_own(name: &str, said: &str) -> bool {
    let said = said.replace('"', "").to_lowercase();
    said.contains(&format!(" as select * from {}__", name.to_lowercase()))
}

/// The text of each view of the store `alias`, by its name with its schema.
fn views(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
) -> Result<BTreeMap<String, String>, AdapterError> {
    let query = sql!(
        "SELECT schema_name || '.' || view_name, sql FROM duckdb_views() \
         WHERE NOT internal AND database_name = ?"
    );
    let batches = connection
        .query_arrow(&query, &[SqlValue::Text(alias.to_owned())])
        .map_err(port)?;
    let mut views = BTreeMap::new();
    for batch in &batches {
        let columns = (0..2).map(|at| batch.column(at).as_string_opt::<i32>());
        if let [Some(names), Some(texts)] = columns.collect::<Vec<_>>()[..] {
            let texts = texts.iter().map(Option::unwrap_or_default);
            let names = names.iter().map(Option::unwrap_or_default);
            views.extend(names.map(str::to_owned).zip(texts.map(str::to_owned)));
        }
    }
    Ok(views)
}

fn replace(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    name: &str,
    read: &SqlText,
) -> Result<(), AdapterError> {
    let view = statements::qualified(alias, name);
    let create = sql!("CREATE OR REPLACE VIEW {view} AS {read}", view, read);
    connection.execute(&create, &[]).map(|_| ()).map_err(port)
}
