//! The statements of the intermediate results a store keeps, and of the table that lists them.

use mergus_ports::{SqlText, quote_qualified, sql};

use super::create_schema;

/// The schema of the store that holds the stored intermediates.
const INTERMEDIATE_SCHEMA: &str = "intermediate";
/// The schema of the store that is of Mergus alone (MG-REQ-0542.3).
pub(crate) const MERGUS_SCHEMA: &str = "mergus";
/// The table of that schema with one row for each stored intermediate.
pub(crate) const STORED_TABLE: &str = "stored";
/// Whether the catalog bound first holds, in the schema bound second, the table bound third.
pub(crate) const HAS_TABLE: SqlText = sql!(
    "SELECT count(*) AS found FROM duckdb_tables() \
                                    WHERE database_name = ? AND schema_name = ? AND table_name = ?"
);

/// `table` of the schema `intermediate` of the catalog `alias`, quoted.
pub(crate) fn intermediate(alias: &str, table: &str) -> SqlText {
    quote_qualified(&[alias, INTERMEDIATE_SCHEMA, table])
}

/// The table of the marks of the stored intermediates of the catalog `alias`, quoted.
fn stored(alias: &str) -> SqlText {
    quote_qualified(&[alias, MERGUS_SCHEMA, STORED_TABLE])
}

/// The statements that create the schema `intermediate` of the catalog `alias` and the table
/// `mergus.stored` when they do not exist.
pub(crate) fn create_stored(alias: &str) -> [SqlText; 3] {
    let stored = stored(alias);
    [
        create_schema(alias, INTERMEDIATE_SCHEMA),
        create_schema(alias, MERGUS_SCHEMA),
        sql!(
            "CREATE TABLE IF NOT EXISTS {stored} (physical VARCHAR, model VARCHAR, \
             fingerprint VARCHAR, environment VARCHAR, written_at TIMESTAMPTZ, \
             used_at TIMESTAMPTZ)",
            stored
        ),
    ]
}

/// The query of the rows of `mergus.stored`, its times in microseconds since the epoch.
pub(crate) fn stored_rows(alias: &str) -> SqlText {
    let stored = stored(alias);
    sql!(
        "SELECT physical, model, fingerprint, environment, epoch_us(written_at) AS written, \
         epoch_us(used_at) AS used FROM {stored} ORDER BY physical",
        stored
    )
}

/// The query of the environment in the row of the table bound first.
pub(crate) fn stored_environment(alias: &str) -> SqlText {
    let stored = stored(alias);
    sql!(
        "SELECT environment FROM {stored} WHERE physical = ?",
        stored
    )
}

/// The statement that deletes the row of the table bound first.
pub(crate) fn delete_stored(alias: &str) -> SqlText {
    let stored = stored(alias);
    sql!("DELETE FROM {stored} WHERE physical = ?", stored)
}

/// The statement that inserts a row of `mergus.stored`, its columns bound in order.
pub(crate) fn insert_stored(alias: &str) -> SqlText {
    let stored = stored(alias);
    sql!(
        "INSERT INTO {stored} VALUES (?, ?, ?, ?, CAST(? AS TIMESTAMPTZ), CAST(? AS TIMESTAMPTZ))",
        stored
    )
}

/// The statement that sets `used_at` to the time bound first in the rows of the `tables` tables
/// bound after it.
pub(crate) fn use_stored(alias: &str, tables: usize) -> SqlText {
    let stored = stored(alias);
    let named = SqlText::join((0..tables).map(|_| sql!("?")), &sql!(", "));
    sql!(
        "UPDATE {stored} SET used_at = CAST(? AS TIMESTAMPTZ) WHERE physical IN ({named})",
        stored,
        named
    )
}

/// The statement that drops `target` when it exists.
pub(crate) fn drop_table(target: &SqlText) -> SqlText {
    sql!("DROP TABLE IF EXISTS {target}", target)
}

/// The statement that creates `target` with the columns and the rows of `stage`.
pub(crate) fn create_filled(target: &SqlText, stage: &SqlText) -> SqlText {
    sql!(
        "CREATE TABLE {target} AS SELECT * FROM {stage}",
        target,
        stage
    )
}

/// The query of every row of `target`.
pub(crate) fn read_all(target: &SqlText) -> SqlText {
    sql!("SELECT * FROM {target}", target)
}
