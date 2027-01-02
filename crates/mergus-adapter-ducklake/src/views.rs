//! The views that give each gold table the name of its declaration, for the readers that use no
//! manifest (MG-REQ-0544.1).

use std::collections::{BTreeMap, BTreeSet};

use arrow::array::AsArray as _;
use mergus_adapter::AdapterError;
use mergus_ports::{
    DatabaseConnection, PortError, SqlText, SqlValue, message, quote_identifier, quote_integer, sql,
};

use crate::StoreView;
use crate::adapter::{has_table, run};
use crate::error::port;
use crate::intermediate::text_column;
use crate::snapshots::single_int;
use crate::sql::{self as statements, parts};

/// A name a commit gives to a physical table (MG-REQ-0544.1).
pub(crate) struct Named {
    pub(crate) name: String,
    pub(crate) physical: String,
    /// The snapshot it is read at; `None` for the latest one.
    pub(crate) version: Option<usize>,
}

/// Gives `names` in the store `alias`, inside the open transaction of `connection`, which also
/// wrote the tables `written`. Those of `takes` are given although a person has them (MG-REQ-0668). A
/// name that says it already is left as it is, so that a commit that changes nothing makes no
/// version. A name that another environment gave to a table of `written` keeps the rows it had:
/// they are what that environment published.
pub(crate) fn move_names(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    (names, takes): (&[Named], &BTreeSet<String>),
    written: &[&str],
) -> Result<(), AdapterError> {
    let views = views(connection, alias)?;
    let is_named = |table: &str| names.iter().any(|named| named.physical == table);
    let others = written.iter().filter(|table| !is_named(table));
    keep_others(connection, alias, &views, others)?;
    for named in names.iter().filter(|named| named.name != named.physical) {
        let read = body(&named.physical, named.version);
        let taken = takes.contains(&named.name);
        if taken {
            vacate(connection, alias, &named.name)?;
        }
        if let Some(said) = views
            .get(&named.name)
            .filter(|said| !taken && !reads_own(&named.name, said))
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

/// Pins each of `views` that reads one of `tables`, which the open transaction wrote again, at the
/// version before it.
fn keep_others<'t>(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    views: &BTreeMap<String, String>,
    tables: impl Iterator<Item = &'t &'t str>,
) -> Result<(), AdapterError> {
    let mut newest = None;
    for table in tables {
        let read = body(table, None);
        let of_it = views.iter().filter(|(_, said)| says(said, &read));
        for name in of_it.map(|(name, _)| name) {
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
    Ok(())
}

/// Makes `views` in the store `alias`, inside the open transaction of `connection`, each after those
/// that it reads.
pub(crate) fn compute(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    mut views: Vec<&StoreView>,
) -> Result<(), AdapterError> {
    while !views.is_empty() {
        let left: BTreeSet<&str> = views.iter().map(|view| view.table.as_str()).collect();
        let waits = |view: &&StoreView| view.reads.iter().any(|it| left.contains(it.as_str()));
        let (waiting, ready): (Vec<_>, Vec<_>) = views.iter().copied().partition(waits);
        // No model reads itself, so some view is always ready.
        let (waiting, ready) = match ready.is_empty() {
            true => (Vec::new(), waiting),
            false => (waiting, ready),
        };
        for view in ready {
            if has_table(connection, (alias, &view.table))? {
                let table = statements::qualified(alias, &view.table);
                run(connection, &statements::drop_table(&table))?;
            }
            replace(connection, alias, &view.table, &view.query)?;
        }
        views = waiting;
    }
    Ok(())
}

/// Drops the view `table` of the store `alias`, inside the open transaction of `connection`, whose
/// name a table takes.
pub(crate) fn leave(
    connection: &mut dyn DatabaseConnection,
    (alias, table): (&str, &str),
) -> Result<(), AdapterError> {
    if has_view(connection, (alias, table))? {
        let view = statements::qualified(alias, table);
        run(connection, &sql!("DROP VIEW {view}", view))?;
    }
    Ok(())
}

/// Takes away each of `names` that Mergus gave in the store `alias`, inside the open transaction of
/// `connection`.
pub(crate) fn forget_names(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    names: &BTreeSet<String>,
) -> Result<(), AdapterError> {
    if names.is_empty() {
        return Ok(());
    }
    let given = given(connection, alias)?;
    for name in names.intersection(&given) {
        leave(connection, (alias, name))?;
    }
    Ok(())
}

/// The names that Mergus gave in the store `alias`, each with its schema.
pub(crate) fn given(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
) -> Result<BTreeSet<String>, AdapterError> {
    let views = views(connection, alias)?.into_iter();
    let views = views.filter(|(name, said)| reads_own(name, said));
    Ok(views.map(|(name, _)| name).collect())
}

/// Whether the store `alias` has the view `name`, as `connection` sees it.
pub(crate) fn has_view(
    connection: &mut dyn DatabaseConnection,
    (alias, name): (&str, &str),
) -> Result<bool, AdapterError> {
    let (schema, view) = parts(name);
    let params = [alias, schema, view].map(|text| SqlValue::Text(text.to_owned()));
    let rows = connection
        .query_arrow(&statements::HAS_VIEW, &params)
        .map_err(port)?;
    Ok(single_int(&rows, &statements::HAS_VIEW)?.unwrap_or(0) > 0)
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
fn reads_own(name: &str, said: &str) -> bool {
    let said = said.replace('"', "").to_lowercase();
    said.contains(&format!(" as select * from {}__", name.to_lowercase()))
}

/// The names of the tables and the views of the store `alias`, each with its schema, that Mergus
/// did not make to give a name.
pub(crate) fn of_persons(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
) -> Result<BTreeSet<String>, AdapterError> {
    let views = views(connection, alias)?.into_iter();
    let views = views.filter(|(name, said)| !reads_own(name, said));
    let mut names: BTreeSet<String> = views.map(|(name, _)| name).collect();
    let query = sql!(
        "SELECT schema_name || '.' || table_name FROM duckdb_tables() WHERE database_name = ?"
    );
    let batches = connection
        .query_arrow(&query, &[SqlValue::Text(alias.to_owned())])
        .map_err(port)?;
    names.extend(text_column(&batches, 0, &query)?);
    Ok(names)
}

/// Drops what a person has in the store `alias` under `name`, in any case, inside the open transaction
/// of `connection`.
fn vacate(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    name: &str,
) -> Result<(), AdapterError> {
    let same = |it: &String| it.to_lowercase() == name.to_lowercase();
    for found in of_persons(connection, alias)?.iter().filter(|it| same(it)) {
        leave(connection, (alias, found))?;
        if has_table(connection, (alias, found))? {
            let table = statements::qualified(alias, found);
            run(connection, &statements::drop_table(&table))?;
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use mergus_ports::{quote_qualified, sql};

    use super::reads_own;

    #[test]
    fn mg_req_0532_5_a_view_of_mergus_reads_the_table_of_its_name() {
        let reads = |name: &str, table: &str| {
            let table = quote_qualified(&["gold", table]);
            let made = sql!("CREATE VIEW x AS SELECT * FROM {table};", table);
            reads_own(name, made.as_str())
        };
        assert!(reads("gold.shop.Sales", "shop.sales__0a1b"));
        assert!(!reads("gold.shop.sales", "shop.sales_2__0a1b"));
        assert!(!reads("gold.shop.sales", "shop.sales"));
    }
}
