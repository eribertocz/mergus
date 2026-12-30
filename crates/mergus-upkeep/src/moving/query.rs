//! What a move asks a database, and what it runs in PostgreSQL itself.

use arrow::array::AsArray as _;
use arrow::datatypes::Int64Type;
use mergus_contracts::text;
use mergus_ports::{DatabaseConnection, SqlText, SqlValue, quote_literal, sql};

use super::{MoveError, failed};

/// Whether the server has the schema `name`.
pub(super) fn has_schema(
    server: &mut dyn DatabaseConnection,
    name: &str,
) -> Result<bool, MoveError> {
    let name = quote_literal(name);
    let query = sql!(
        "SELECT count(*) FROM pg_namespace WHERE nspname = {name}",
        name
    );
    Ok(asked(server, &query)? > 0)
}

/// Whether the schema `name` has the comment `mark` of a move.
pub(super) fn has_mark(
    server: &mut dyn DatabaseConnection,
    name: &str,
    mark: &str,
) -> Result<bool, MoveError> {
    let (name, mark) = (quote_literal(name), quote_literal(mark));
    let query = sql!(
        "SELECT count(*) FROM pg_namespace WHERE nspname = {name} \
         AND obj_description(oid, 'pg_namespace') = {mark}",
        name,
        mark
    );
    Ok(asked(server, &query)? > 0)
}

/// Whether anything is in the schema `name`: what PostgreSQL would drop with it.
pub(super) fn holds(server: &mut dyn DatabaseConnection, name: &str) -> Result<bool, MoveError> {
    let name = quote_literal(name);
    let query = sql!(
        "SELECT count(*) FROM pg_depend d JOIN pg_namespace n ON n.oid = d.refobjid \
         WHERE d.refclassid = 'pg_namespace'::regclass AND n.nspname = {name}",
        name
    );
    Ok(asked(server, &query)? > 0)
}

/// Runs `statement` in PostgreSQL itself.
pub(super) fn run(
    server: &mut dyn DatabaseConnection,
    statement: &SqlText,
) -> Result<(), MoveError> {
    server
        .execute(
            &sql!("CALL postgres_execute('server', ?)"),
            &[SqlValue::Text(statement.as_str().to_owned())],
        )
        .map(|_| ())
        .map_err(failed(text!("upkeep-move-to-make")))
}

/// The number that `query`, run in PostgreSQL itself, gives.
pub(super) fn asked(
    server: &mut dyn DatabaseConnection,
    query: &SqlText,
) -> Result<i64, MoveError> {
    let query = quote_literal(query.as_str());
    number(
        server,
        &sql!("SELECT * FROM postgres_query('server', {query})", query),
    )
}

/// The number that `query` gives.
pub(super) fn number(
    session: &mut dyn DatabaseConnection,
    query: &SqlText,
) -> Result<i64, MoveError> {
    let batches = session
        .query_arrow(query, &[])
        .map_err(failed(text!("upkeep-move-to-read-back")))?;
    let first = batches.iter().find(|batch| batch.num_rows() > 0);
    let column = first.and_then(|batch| batch.column(0).as_primitive_opt::<Int64Type>());
    Ok(column.map_or(0, |column| column.value(0)))
}

/// The texts of the first column that `query` gives with the texts `values`.
pub(super) fn texts(
    session: &mut dyn DatabaseConnection,
    query: &SqlText,
    values: &[&str],
) -> Result<Vec<String>, MoveError> {
    let values: Vec<_> = values
        .iter()
        .map(|value| SqlValue::Text((*value).to_owned()))
        .collect();
    let batches = session
        .query_arrow(query, &values)
        .map_err(failed(text!("upkeep-move-to-read-back")))?;
    let mut found = Vec::new();
    for batch in &batches {
        if let Some(column) = batch.column(0).as_string_opt::<i32>() {
            found.extend(column.iter().flatten().map(str::to_owned));
        }
    }
    Ok(found)
}
