//! The SQL text of the adapter. Values are always bound; identifiers are quoted by
//! [`quote_identifier`] (MG-REQ-0007).

use std::sync::LazyLock;

use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use mergus_ports::{SqlText, quote_identifier, quote_integer, quote_qualified, sql};

use crate::DuckLakeError;

/// The Arrow types the adapter stores exactly, with their DuckDB type: the fixed types of
/// [`FIXED`], timestamps in microseconds without and with the UTC time zone, and every
/// decimal DuckDB stores, of precision 1 to 38.
pub(crate) static TYPES: LazyLock<Vec<(DataType, SqlText)>> = LazyLock::new(|| {
    let timestamps = [
        (
            DataType::Timestamp(TimeUnit::Microsecond, None),
            sql!("TIMESTAMP"),
        ),
        (
            DataType::Timestamp(TimeUnit::Microsecond, Some(UTC.into())),
            sql!("TIMESTAMPTZ"),
        ),
    ];
    let decimals = (1..=MAX_DECIMAL_PRECISION).flat_map(|precision| {
        (0..=precision).map(move |scale| {
            let data_type = DataType::Decimal128(precision, scale.cast_signed());
            let duckdb_type = sql!(
                "DECIMAL({precision},{scale})",
                precision = quote_integer(usize::from(precision)),
                scale = quote_integer(usize::from(scale))
            );
            (data_type, duckdb_type)
        })
    });
    FIXED
        .into_iter()
        .chain(timestamps)
        .chain(decimals)
        .collect()
});

/// The DuckDB type the adapter stores a column of `data_type` as, `None` for a type it does
/// not store exactly: the one mapping of Arrow types to gold storage types.
#[must_use]
pub fn storage_type(data_type: &DataType) -> Option<&'static SqlText> {
    TYPES
        .iter()
        .find(|(stored, _)| stored == data_type)
        .map(|(_, duckdb_type)| duckdb_type)
}

/// The name [`TYPES`] gives the DuckDB type `described`, which a description spells out.
pub(crate) fn stored_name(described: &str) -> &str {
    match described {
        "TIMESTAMP WITH TIME ZONE" => "TIMESTAMPTZ",
        name => name,
    }
}

/// The Arrow types with one DuckDB type each.
const FIXED: [(DataType, SqlText); 14] = [
    (DataType::Boolean, sql!("BOOLEAN")),
    (DataType::Int8, sql!("TINYINT")),
    (DataType::Int16, sql!("SMALLINT")),
    (DataType::Int32, sql!("INTEGER")),
    (DataType::Int64, sql!("BIGINT")),
    (DataType::UInt8, sql!("UTINYINT")),
    (DataType::UInt16, sql!("USMALLINT")),
    (DataType::UInt32, sql!("UINTEGER")),
    (DataType::UInt64, sql!("UBIGINT")),
    (DataType::Float32, sql!("FLOAT")),
    (DataType::Float64, sql!("DOUBLE")),
    (DataType::Utf8, sql!("VARCHAR")),
    (DataType::Binary, sql!("BLOB")),
    (DataType::Date32, sql!("DATE")),
];

/// The time zone of a `TIMESTAMPTZ` column, as Arrow names it.
const UTC: &str = "UTC";

/// The largest precision of a DuckDB `DECIMAL`.
const MAX_DECIMAL_PRECISION: u8 = 38;

/// Whether `snapshot_id` names a snapshot of the catalog bound first.
pub(crate) const SNAPSHOT_EXISTS: SqlText =
    sql!("SELECT count(*) AS found FROM ducklake_snapshots(?) WHERE snapshot_id = ?");
/// The newest snapshot of the catalog bound first.
pub(crate) const LATEST: SqlText =
    sql!("SELECT max(snapshot_id) AS snapshot_id FROM ducklake_snapshots(?)");
/// Every snapshot of the catalog bound first, with its time in microseconds since the epoch.
pub(crate) const SNAPSHOTS: SqlText = sql!(
    "SELECT snapshot_id, epoch_us(snapshot_time) AS micros \
                                    FROM ducklake_snapshots(?) ORDER BY snapshot_id"
);
/// Expires one snapshot of a catalog.
pub(crate) const EXPIRE: SqlText = sql!("CALL ducklake_expire_snapshots(?, versions => [?])");
/// Deletes the files of expired snapshots of a catalog.
pub(crate) const CLEANUP: SqlText = sql!("CALL ducklake_cleanup_old_files(?, cleanup_all => true)");
/// The prefix DuckLake gives the alias of the metadata catalog of the catalog it attaches.
const METADATA_PREFIX: &str = "__ducklake_metadata_";

/// The query whether the catalog attached as `alias` holds, in its schema `main`, a table
/// named as bound first at the snapshot bound second and third: read from its metadata,
/// since `ducklake_table_info` lists the tables of the current snapshot only.
pub(crate) fn table_exists(alias: &str) -> SqlText {
    let metadata = quote_identifier(&format!("{METADATA_PREFIX}{alias}"));
    sql!(
        "SELECT count(*) AS found FROM {metadata}.ducklake_table AS t \
         JOIN {metadata}.ducklake_schema AS s \
         ON s.schema_id = t.schema_id \
         WHERE s.schema_name = 'main' AND t.table_name = ? \
         AND t.begin_snapshot <= ? AND (t.end_snapshot IS NULL OR t.end_snapshot > ?)",
        metadata
    )
}
/// The bytes of the data files and delete files of the table bound second, of the catalog
/// bound first, at the snapshot bound third.
pub(crate) const FILE_BYTES: SqlText = sql!(
    "SELECT CAST(coalesce(sum(data_file_size_bytes), 0) \
                                     + coalesce(sum(delete_file_size_bytes), 0) AS BIGINT) AS bytes \
                                     FROM ducklake_list_files(?, ?, snapshot_version => ?)"
);
pub(crate) const BEGIN: SqlText = sql!("BEGIN TRANSACTION");
pub(crate) const COMMIT: SqlText = sql!("COMMIT");
pub(crate) const ROLLBACK: SqlText = sql!("ROLLBACK");

/// The statement that creates the staging table `stage` with the columns of `schema`.
///
/// # Errors
///
/// Fails with [`DuckLakeError::UnsupportedType`] for a column of a type not in [`TYPES`].
pub(crate) fn create_stage(stage: &str, schema: &Schema) -> Result<SqlText, DuckLakeError> {
    let mut columns = Vec::new();
    for field in schema.fields() {
        let duckdb_type =
            storage_type(field.data_type()).ok_or_else(|| DuckLakeError::UnsupportedType {
                column: field.name().clone(),
                data_type: field.data_type().clone(),
            })?;
        let name = quote_identifier(field.name());
        columns.push(sql!("{name} {duckdb_type}", name, duckdb_type));
    }
    let stage = quote_identifier(stage);
    let columns = SqlText::join(columns, &sql!(", "));
    Ok(sql!("CREATE TABLE {stage} ({columns})", stage, columns))
}

/// `table` of the catalog `alias`, quoted.
pub(crate) fn qualified(alias: &str, table: &str) -> SqlText {
    quote_qualified(&[alias, table])
}

/// The statement that creates `target` with the columns of `stage` when it does not exist.
pub(crate) fn create_target(target: &SqlText, stage: &SqlText) -> SqlText {
    sql!(
        "CREATE TABLE IF NOT EXISTS {target} AS SELECT * FROM {stage} LIMIT 0",
        target,
        stage
    )
}

/// The query of the names of the columns of `target`.
pub(crate) fn column_names(target: &SqlText) -> SqlText {
    sql!("SELECT column_name FROM (DESCRIBE {target})", target)
}

/// The statement that adds the column `field` to `target`, nullable (MG-REQ-0285.1).
///
/// # Errors
///
/// Fails with [`DuckLakeError::UnsupportedType`] for a column of a type not in [`TYPES`].
pub(crate) fn add_column(target: &SqlText, field: &Field) -> Result<SqlText, DuckLakeError> {
    let duckdb_type =
        storage_type(field.data_type()).ok_or_else(|| DuckLakeError::UnsupportedType {
            column: field.name().clone(),
            data_type: field.data_type().clone(),
        })?;
    let column = quote_identifier(field.name());
    let sql = sql!(
        "ALTER TABLE {target} ADD COLUMN {column} {duckdb_type}",
        target,
        column,
        duckdb_type
    );
    Ok(sql)
}

/// The statement that deletes every row of `target`.
pub(crate) fn delete_all(target: &SqlText) -> SqlText {
    sql!("DELETE FROM {target}", target)
}

/// The statement that inserts the rows of `stage` into `target`, matching columns by name.
pub(crate) fn insert(target: &SqlText, stage: &SqlText) -> SqlText {
    sql!(
        "INSERT INTO {target} BY NAME SELECT * FROM {stage}",
        target,
        stage
    )
}

/// The statement that drops the staging table `stage`.
pub(crate) fn drop_stage(stage: &SqlText) -> SqlText {
    sql!("DROP TABLE {stage}", stage)
}

/// [`drop_stage`] of a staging table that may not have been created.
pub(crate) fn drop_stage_if_exists(stage: &SqlText) -> SqlText {
    sql!("DROP TABLE IF EXISTS {stage}", stage)
}

/// The statement that deletes the rows of `target` whose key, its columns `key`, is one of
/// the rows of the staging table `keys`; NULL equals NULL.
pub(crate) fn delete_keys(target: &SqlText, keys: &SqlText, key: &[String]) -> SqlText {
    let on = same_key(&sql!("t"), key);
    sql!(
        "DELETE FROM {target} AS t WHERE EXISTS (SELECT 1 FROM {keys} AS k WHERE {on})",
        target,
        keys,
        on
    )
}

/// The query that reads, at the snapshot bound first, the rows of `target` whose key is one
/// of the rows of the staging table `keys`, whose columns are `key`; NULL equals NULL.
pub(crate) fn read_keys(target: &SqlText, keys: &SqlText, key: &[String]) -> SqlText {
    let on = same_key(&sql!("t"), key);
    sql!(
        "SELECT t.* FROM (SELECT * FROM {target} AT (VERSION => ?)) AS t \
         SEMI JOIN {keys} AS k ON {on}",
        target,
        keys,
        on
    )
}

/// The condition that the row of `rows` has the key, its columns `key`, of the row `k`.
fn same_key(rows: &SqlText, key: &[String]) -> SqlText {
    let pairs = key.iter().map(|column| {
        let column = quote_identifier(column);
        sql!(
            "{rows}.{column} IS NOT DISTINCT FROM k.{column}",
            rows,
            column
        )
    });
    SqlText::join(pairs, &sql!(" AND "))
}

/// The query that reads, at the snapshot bound first, the rows of `target` whose text column
/// `column` is the value bound second, or greater than it when `after` is set.
pub(crate) fn read_loads(target: &SqlText, column: &str, after: bool) -> SqlText {
    let column = quote_identifier(column);
    let is = if after { sql!(">") } else { sql!("=") };
    sql!(
        "SELECT * FROM {target} AT (VERSION => ?) WHERE {column} {is} ?",
        target,
        column,
        is
    )
}

/// The query that reads `target` at the snapshot bound first.
pub(crate) fn read_at(target: &SqlText) -> SqlText {
    sql!("SELECT * FROM {target} AT (VERSION => ?)", target)
}

/// The schema of the raw catalog that holds the stored intermediates (MG-REQ-0526).
pub(crate) const INTERMEDIATE_SCHEMA: &str = "intermediate";
/// The table of that schema with one row per stored intermediate (MG-REQ-0526.2).
pub(crate) const STORED_TABLE: &str = "mergus_stored";
/// Whether the catalog bound first holds, in the schema bound second, the table bound third.
pub(crate) const HAS_TABLE: SqlText = sql!(
    "SELECT count(*) AS found FROM duckdb_tables() \
                                    WHERE database_name = ? AND schema_name = ? AND table_name = ?"
);

/// `table` of the schema `intermediate` of the catalog `alias`, quoted.
pub(crate) fn intermediate(alias: &str, table: &str) -> SqlText {
    quote_qualified(&[alias, INTERMEDIATE_SCHEMA, table])
}

/// The statements that create the schema `intermediate` of the catalog `alias` and its table
/// `mergus_stored` when they do not exist.
pub(crate) fn create_stored(alias: &str) -> [SqlText; 2] {
    let schema = quote_qualified(&[alias, INTERMEDIATE_SCHEMA]);
    let stored = intermediate(alias, STORED_TABLE);
    [
        sql!("CREATE SCHEMA IF NOT EXISTS {schema}", schema),
        sql!(
            "CREATE TABLE IF NOT EXISTS {stored} (physical VARCHAR, model VARCHAR, \
             fingerprint VARCHAR, environment VARCHAR, written_at TIMESTAMPTZ, \
             used_at TIMESTAMPTZ)",
            stored
        ),
    ]
}

/// The query of the rows of `mergus_stored`, its times in microseconds since the epoch.
pub(crate) fn stored_rows(alias: &str) -> SqlText {
    let stored = intermediate(alias, STORED_TABLE);
    sql!(
        "SELECT physical, model, fingerprint, environment, epoch_us(written_at) AS written, \
         epoch_us(used_at) AS used FROM {stored} ORDER BY physical",
        stored
    )
}

/// The query of the environment in the row of the table bound first.
pub(crate) fn stored_environment(alias: &str) -> SqlText {
    let stored = intermediate(alias, STORED_TABLE);
    sql!(
        "SELECT environment FROM {stored} WHERE physical = ?",
        stored
    )
}

/// The statement that deletes the row of the table bound first.
pub(crate) fn delete_stored(alias: &str) -> SqlText {
    let stored = intermediate(alias, STORED_TABLE);
    sql!("DELETE FROM {stored} WHERE physical = ?", stored)
}

/// The statement that inserts a row of `mergus_stored`, its columns bound in order.
pub(crate) fn insert_stored(alias: &str) -> SqlText {
    let stored = intermediate(alias, STORED_TABLE);
    sql!(
        "INSERT INTO {stored} VALUES (?, ?, ?, ?, CAST(? AS TIMESTAMPTZ), CAST(? AS TIMESTAMPTZ))",
        stored
    )
}

/// The statement that sets `used_at` to the time bound first in the row of the table bound
/// second.
pub(crate) fn use_stored(alias: &str) -> SqlText {
    let stored = intermediate(alias, STORED_TABLE);
    sql!(
        "UPDATE {stored} SET used_at = CAST(? AS TIMESTAMPTZ) WHERE physical = ?",
        stored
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
