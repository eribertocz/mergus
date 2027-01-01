//! The statements of the intermediate results a store keeps, and of the table that lists them.

use mergus_ports::{SqlText, sql};

use super::{create_schema, qualified};

/// The schema of the store that holds the stored intermediates.
const INTERMEDIATE_SCHEMA: &str = "intermediate";
/// How the name of a stored intermediate begins.
pub(crate) const INTERMEDIATE: &str = "intermediate.";
/// The schema of the store that is of Mergus alone (MG-REQ-0542.3).
const MERGUS_SCHEMA: &str = "mergus";
/// The table with one row for each stored result.
pub(crate) const STORED: &str = "mergus.stored";
/// The table with the last publication of each environment.
pub(crate) const PUBLICATION: &str = "mergus.publication";
/// Whether the catalog bound first holds, in the schema bound second, the table bound third.
pub(crate) const HAS_TABLE: SqlText = sql!(
    "SELECT count(*) AS found FROM duckdb_tables() \
                                    WHERE database_name = ? AND schema_name = ? AND table_name = ?"
);

/// Whether the catalog bound first holds, in the schema bound second, the view bound third.
pub(crate) const HAS_VIEW: SqlText = sql!(
    "SELECT count(*) AS found FROM duckdb_views() \
     WHERE database_name = ? AND schema_name = ? AND view_name = ?"
);

/// The table of the rows of the stored results of the catalog `alias`, quoted.
fn stored(alias: &str) -> SqlText {
    qualified(alias, STORED)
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
             shape VARCHAR)",
            stored
        ),
    ]
}

/// The query of the rows of `mergus.stored`, its times in microseconds since the epoch.
pub(crate) fn stored_rows(alias: &str) -> SqlText {
    let stored = stored(alias);
    sql!(
        "SELECT physical, model, fingerprint, environment, epoch_us(written_at) AS written, shape \
         FROM {stored} ORDER BY physical",
        stored
    )
}

/// The query of the table and the environment of each stored result.
pub(crate) fn stored_environments(alias: &str) -> SqlText {
    let stored = stored(alias);
    sql!("SELECT physical, environment FROM {stored}", stored)
}

/// The statements that create the table `mergus.publication` of the catalog `alias` when it is
/// missing.
pub(crate) fn create_publication(alias: &str) -> [SqlText; 2] {
    let publication = qualified(alias, PUBLICATION);
    [
        create_schema(alias, MERGUS_SCHEMA),
        sql!(
            "CREATE TABLE IF NOT EXISTS {publication} (environment VARCHAR, \
             manifest_id VARCHAR, document VARCHAR)",
            publication
        ),
    ]
}

/// The query of the publication of the environment bound first, with the version it committed.
pub(crate) fn publication(alias: &str) -> SqlText {
    let publication = qualified(alias, PUBLICATION);
    sql!(
        "SELECT manifest_id, document, snapshot_id FROM {publication} WHERE environment = ?",
        publication
    )
}

/// The statement that deletes the publication of the environment bound first.
pub(crate) fn delete_publication(alias: &str) -> SqlText {
    let publication = qualified(alias, PUBLICATION);
    sql!(
        "DELETE FROM {publication} WHERE environment = ?",
        publication
    )
}

/// The statement that deletes the publication of the environment bound first whose manifest is the
/// one bound second.
pub(crate) fn withdraw_publication(alias: &str) -> SqlText {
    let publication = qualified(alias, PUBLICATION);
    sql!(
        "DELETE FROM {publication} WHERE environment = ? AND manifest_id = ?",
        publication
    )
}

/// The statement that inserts a publication, its columns bound in order.
pub(crate) fn insert_publication(alias: &str) -> SqlText {
    let publication = qualified(alias, PUBLICATION);
    sql!("INSERT INTO {publication} VALUES (?, ?, ?)", publication)
}

/// The statement that deletes the rows of the `count` tables bound.
pub(crate) fn delete_stored(alias: &str, count: usize) -> SqlText {
    let (stored, tables) = (stored(alias), SqlText::placeholders(count));
    sql!(
        "DELETE FROM {stored} WHERE physical IN ({tables})",
        stored,
        tables
    )
}

/// The statement that inserts `count` rows of `mergus.stored`, the columns of each bound in order.
pub(crate) fn insert_stored(alias: &str, count: usize) -> SqlText {
    let stored = stored(alias);
    let row = sql!("(?, ?, ?, ?, CAST(? AS TIMESTAMPTZ), ?)");
    let rows = SqlText::join(std::iter::repeat_n(row, count), &sql!(", "));
    sql!("INSERT INTO {stored} VALUES {rows}", stored, rows)
}

/// The statement that drops `target` when it exists.
pub(crate) fn drop_table(target: &SqlText) -> SqlText {
    sql!("DROP TABLE IF EXISTS {target}", target)
}

/// The query of every row of `target`.
pub(crate) fn read_all(target: &SqlText) -> SqlText {
    sql!("SELECT * FROM {target}", target)
}
