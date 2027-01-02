//! The names of a store that a person took: a table that Mergus did not make is never changed by it
//! (MG-REQ-0532.5).

use std::collections::BTreeSet;

use arrow::array::AsArray as _;
use mergus_adapter_ducklake::{STORE, reads_own};
use mergus_contracts::{Diagnostic, text};
use mergus_ports::{
    Database, DatabaseConnection, DuckLakeAccess, DuckLakeCatalog, PortError, SqlValue, sql,
};

use mergus_project::Model;

use crate::ProjectView;

/// The code of a name taken by a table that Mergus did not make.
const TAKEN: &str = "MG-0517";

/// The refusal of each name that the project of `view` gives to a table, and that a table or a view
/// of a person has already in the store `catalog`. The store is attached read-only.
///
/// # Errors
///
/// Fails as the database does when the store cannot be read.
pub(crate) fn taken(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
    view: &ProjectView,
) -> Result<Vec<Diagnostic>, PortError> {
    let mut connection = database.connect_own()?;
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    connection.attach_ducklake(catalog, &access)?;
    let raw = view.read.configuration.raw_tables().into_iter();
    let raw: BTreeSet<String> = raw.map(|name| name.to_lowercase()).collect();
    let models = view.read.layout.models.iter();
    let published: BTreeSet<String> = models
        .filter(|model| Model::is_published(&model.name))
        .map(|model| model.name.to_lowercase())
        .collect();
    let taken = |name: &str, said: Option<&str>| {
        let lower = name.to_lowercase();
        match lower.starts_with("raw.") {
            true => raw.contains(&lower) && said != Some(LOADED),
            false => published.contains(&lower) && !said.is_some_and(|said| reads_own(name, said)),
        }
    };
    let there = named(connection.as_mut())?;
    let there = there
        .iter()
        .filter(|(name, said)| taken(name, said.as_deref()));
    Ok(there.map(|(name, _)| refusal(name)).collect())
}

/// What [`named`] says of a table with the columns that Mergus adds to each raw table: a load that
/// stopped left it without its mark in `mergus.loads`.
const LOADED: &str = "loaded";

/// Each table and view of the store, by its name with its schema: a view with its text, and a table
/// that a load made with [`LOADED`].
fn named(
    connection: &mut dyn DatabaseConnection,
) -> Result<Vec<(String, Option<String>)>, PortError> {
    // DuckLake reads its catalog at the first use of it, and the parts of a query are used at the
    // same time: without this one it reads all of it three times.
    let first = sql!("SELECT count(*) FROM duckdb_tables() WHERE database_name = ?");
    connection.query_arrow(&first, &[SqlValue::Text(STORE.to_owned())])?;
    let query = sql!(
        "SELECT schema_name || '.' || table_name, \
         CASE WHEN count(*) FILTER (column_name IN ('_load_id', '_extracted_at')) = 2 THEN ? END \
         FROM duckdb_columns() WHERE database_name = ? GROUP BY ALL \
         HAVING (schema_name, table_name) NOT IN \
         (SELECT (schema_name, view_name) FROM duckdb_views() WHERE database_name = ?) \
         UNION ALL SELECT schema_name || '.' || view_name, sql FROM duckdb_views() \
         WHERE NOT internal AND database_name = ? ORDER BY 1"
    );
    let values = [LOADED, STORE, STORE, STORE].map(|value| SqlValue::Text(value.to_owned()));
    let mut found = Vec::new();
    for batch in connection.query_arrow(&query, &values)? {
        let columns = (0..2).map(|at| batch.column(at).as_string_opt::<i32>());
        if let [Some(names), Some(said)] = columns.collect::<Vec<_>>()[..] {
            let rows = names.iter().zip(said);
            found.extend(
                rows.filter_map(|(name, said)| Some((name?.to_owned(), said.map(str::to_owned)))),
            );
        }
    }
    Ok(found)
}

fn refusal(name: &str) -> Diagnostic {
    Diagnostic {
        hint: Some(text!("cycle-free-the-name", name)),
        ..Diagnostic::of_code(TAKEN, text!("cycle-name-of-a-person", name))
    }
}
