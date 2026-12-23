//! The SQL text of the adapter. Values are always bound; identifiers are quoted by
//! [`quote_identifier`] (MG-REQ-0007).

use std::sync::LazyLock;

use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use mergus_ports::quote_identifier;
use mergus_ports::types::duckdb_type;

use crate::DuckLakeError;

/// The Arrow types the adapter stores exactly, with their DuckDB type: the ones a run carries
/// (MG-REQ-0604), by the one table of types, every instant with a time zone in UTC, and every
/// decimal DuckDB stores, of precision 1 to 38.
pub(crate) static TYPES: LazyLock<Vec<(DataType, String)>> = LazyLock::new(|| {
    let units = [
        TimeUnit::Microsecond,
        TimeUnit::Second,
        TimeUnit::Millisecond,
        TimeUnit::Nanosecond,
    ];
    let instants = units.into_iter().flat_map(|unit| {
        let zoned = DataType::Timestamp(unit, Some(UTC.into()));
        [DataType::Timestamp(unit, None), zoned]
    });
    let decimals = (1..=MAX_DECIMAL_PRECISION).flat_map(|precision| {
        (0..=precision).map(move |scale| DataType::Decimal128(precision, scale.cast_signed()))
    });
    FIXED
        .into_iter()
        .chain(instants)
        .chain(decimals)
        .filter_map(|data_type| {
            let stored = duckdb_type(&data_type)?;
            Some((data_type, stored_name(&stored).to_owned()))
        })
        .collect()
});

/// The DuckDB type the adapter stores a column of `data_type` as, `None` for a type it does
/// not store exactly: the one mapping of Arrow types to gold storage types. An instant is
/// stored without the zone it is shown in.
#[must_use]
pub fn storage_type(data_type: &DataType) -> Option<&'static str> {
    let data_type = in_utc(data_type);
    TYPES
        .iter()
        .find(|(stored, _)| *stored == data_type)
        .map(|(_, duckdb_type)| duckdb_type.as_str())
}

/// `data_type`, an instant with a time zone in UTC, as the adapter gives it back.
#[must_use]
pub fn in_utc(data_type: &DataType) -> DataType {
    match data_type {
        DataType::Timestamp(unit, Some(_)) => DataType::Timestamp(*unit, Some(UTC.into())),
        other => other.clone(),
    }
}

/// The name [`TYPES`] gives the DuckDB type `described`, which a description spells out.
pub(crate) fn stored_name(described: &str) -> &str {
    match described {
        "TIMESTAMP WITH TIME ZONE" => "TIMESTAMPTZ",
        name => name,
    }
}

/// The Arrow types stored exactly but for instants and decimals.
const FIXED: [DataType; 15] = [
    DataType::Boolean,
    DataType::Int8,
    DataType::Int16,
    DataType::Int32,
    DataType::Int64,
    DataType::UInt8,
    DataType::UInt16,
    DataType::UInt32,
    DataType::UInt64,
    DataType::Float32,
    DataType::Float64,
    DataType::Utf8,
    DataType::Binary,
    DataType::Date32,
    DataType::Time64(TimeUnit::Microsecond),
];

/// The time zone of a `TIMESTAMPTZ` column, as Arrow names it.
const UTC: &str = "UTC";

/// The largest precision of a DuckDB `DECIMAL`.
const MAX_DECIMAL_PRECISION: u8 = 38;

/// Whether `snapshot_id` names a snapshot of the catalog bound first.
pub(crate) const SNAPSHOT_EXISTS: &str =
    "SELECT count(*) AS found FROM ducklake_snapshots(?) WHERE snapshot_id = ?";
/// The newest snapshot of the catalog bound first.
pub(crate) const LATEST: &str = "SELECT max(snapshot_id) AS snapshot_id FROM ducklake_snapshots(?)";
/// Every snapshot of the catalog bound first, with its time in microseconds since the epoch.
pub(crate) const SNAPSHOTS: &str = "SELECT snapshot_id, epoch_us(snapshot_time) AS micros \
                                    FROM ducklake_snapshots(?) ORDER BY snapshot_id";
/// Expires one snapshot of a catalog.
pub(crate) const EXPIRE: &str = "CALL ducklake_expire_snapshots(?, versions => [?])";
/// Deletes the files of expired snapshots of a catalog.
pub(crate) const CLEANUP: &str = "CALL ducklake_cleanup_old_files(?, cleanup_all => true)";
/// The prefix DuckLake gives the alias of the metadata catalog of the catalog it attaches.
const METADATA_PREFIX: &str = "__ducklake_metadata_";

/// The query whether the catalog attached as `alias` holds, in its schema `main`, a table
/// named as bound first at the snapshot bound second and third: read from its metadata,
/// since `ducklake_table_info` lists the tables of the current snapshot only.
pub(crate) fn table_exists(alias: &str) -> String {
    let metadata = quote_identifier(&format!("{METADATA_PREFIX}{alias}"));
    format!(
        // sql: identifiers quoted by quote_identifier
        "SELECT count(*) AS found FROM {metadata}.ducklake_table AS t \
         JOIN {metadata}.ducklake_schema AS s \
         ON s.schema_id = t.schema_id \
         WHERE s.schema_name = 'main' AND t.table_name = ? \
         AND t.begin_snapshot <= ? AND (t.end_snapshot IS NULL OR t.end_snapshot > ?)"
    )
}
/// The bytes of the data files and delete files of the table bound second, of the catalog
/// bound first, at the snapshot bound third.
pub(crate) const FILE_BYTES: &str = "SELECT CAST(coalesce(sum(data_file_size_bytes), 0) \
                                     + coalesce(sum(delete_file_size_bytes), 0) AS BIGINT) AS bytes \
                                     FROM ducklake_list_files(?, ?, snapshot_version => ?)";
pub(crate) const BEGIN: &str = "BEGIN TRANSACTION";
pub(crate) const COMMIT: &str = "COMMIT";
pub(crate) const ROLLBACK: &str = "ROLLBACK";

/// The statement that creates the staging table `stage` with the columns of `schema`.
///
/// # Errors
///
/// Fails with [`DuckLakeError::UnsupportedType`] for a column of a type not in [`TYPES`].
pub(crate) fn create_stage(stage: &str, schema: &Schema) -> Result<String, DuckLakeError> {
    let mut columns = Vec::new();
    for field in schema.fields() {
        let duckdb_type =
            storage_type(field.data_type()).ok_or_else(|| DuckLakeError::UnsupportedType {
                column: field.name().clone(),
                data_type: field.data_type().clone(),
            })?;
        columns.push(format!("{} {duckdb_type}", quote_identifier(field.name())));
    }
    let stage = quote_identifier(stage);
    let columns = columns.join(", ");
    // sql: identifiers quoted by quote_identifier
    Ok(format!("CREATE TABLE {stage} ({columns})"))
}

/// `table` of the catalog `alias`, quoted.
pub(crate) fn qualified(alias: &str, table: &str) -> String {
    format!("{}.{}", quote_identifier(alias), quote_identifier(table))
}

/// The statement that creates `target` with the columns of `stage` when it does not exist.
pub(crate) fn create_target(target: &str, stage: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("CREATE TABLE IF NOT EXISTS {target} AS SELECT * FROM {stage} LIMIT 0")
}

/// The query of the names of the columns of `target`.
pub(crate) fn column_names(target: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("SELECT column_name FROM (DESCRIBE {target})")
}

/// The statement that adds the column `field` to `target`, nullable (MG-REQ-0285.1).
///
/// # Errors
///
/// Fails with [`DuckLakeError::UnsupportedType`] for a column of a type not in [`TYPES`].
pub(crate) fn add_column(target: &str, field: &Field) -> Result<String, DuckLakeError> {
    let duckdb_type =
        storage_type(field.data_type()).ok_or_else(|| DuckLakeError::UnsupportedType {
            column: field.name().clone(),
            data_type: field.data_type().clone(),
        })?;
    let column = quote_identifier(field.name());
    // sql: identifiers quoted by quote_identifier; the type is one of TYPES
    let sql = format!("ALTER TABLE {target} ADD COLUMN {column} {duckdb_type}");
    Ok(sql)
}

/// The statement that deletes every row of `target`.
pub(crate) fn delete_all(target: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("DELETE FROM {target}")
}

/// The statement that inserts the rows of `stage` into `target`, matching columns by name.
pub(crate) fn insert(target: &str, stage: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("INSERT INTO {target} BY NAME SELECT * FROM {stage}")
}

/// The statement that drops the staging table `stage`.
pub(crate) fn drop_stage(stage: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("DROP TABLE {stage}")
}

/// [`drop_stage`] of a staging table that may not have been created.
pub(crate) fn drop_stage_if_exists(stage: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("DROP TABLE IF EXISTS {stage}")
}

/// The statement that deletes the rows of `target` whose key, its columns `key`, is one of
/// the rows of the staging table `keys`; NULL equals NULL.
pub(crate) fn delete_keys(target: &str, keys: &str, key: &[String]) -> String {
    let on = same_key("t", key);
    // sql: identifiers quoted by quote_identifier
    format!("DELETE FROM {target} AS t WHERE EXISTS (SELECT 1 FROM {keys} AS k WHERE {on})")
}

/// The query that reads, at the snapshot bound first, the rows of `target` whose key is one
/// of the rows of the staging table `keys`, whose columns are `key`; NULL equals NULL.
pub(crate) fn read_keys(target: &str, keys: &str, key: &[String]) -> String {
    let on = same_key("t", key);
    format!(
        // sql: identifiers quoted by quote_identifier
        "SELECT t.* FROM (SELECT * FROM {target} AT (VERSION => ?)) AS t \
         SEMI JOIN {keys} AS k ON {on}"
    )
}

/// The condition that the row of `rows` has the key, its columns `key`, of the row `k`.
fn same_key(rows: &str, key: &[String]) -> String {
    key.iter()
        .map(|column| {
            let column = quote_identifier(column);
            // sql: identifiers quoted by quote_identifier
            format!("{rows}.{column} IS NOT DISTINCT FROM k.{column}")
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// The query that reads, at the snapshot bound first, the rows of `target` whose text column
/// `column` is the value bound second, or greater than it when `after` is set.
pub(crate) fn read_loads(target: &str, column: &str, after: bool) -> String {
    let column = quote_identifier(column);
    let is = if after { ">" } else { "=" };
    // sql: identifiers quoted by quote_identifier
    format!("SELECT * FROM {target} AT (VERSION => ?) WHERE {column} {is} ?")
}

/// The query that reads `target` at the snapshot bound first.
pub(crate) fn read_at(target: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("SELECT * FROM {target} AT (VERSION => ?)")
}

/// The schema that [`empty_schema`] creates and drops.
const EMPTY_SCHEMA: &str = "mergus_snapshot";

/// The statements that make a snapshot of the catalog `alias` without changing a table: they
/// create an empty schema and drop it, after one that an interrupted run left.
pub(crate) fn empty_schema(alias: &str) -> [String; 3] {
    let schema = qualified(alias, EMPTY_SCHEMA);
    // sql: identifiers quoted by quote_identifier
    let left = format!("DROP SCHEMA IF EXISTS {schema}");
    // sql: identifiers quoted by quote_identifier
    let create = format!("CREATE SCHEMA {schema}");
    // sql: identifiers quoted by quote_identifier
    let drop = format!("DROP SCHEMA {schema}");
    [left, create, drop]
}

/// The schema of the raw catalog that holds the stored intermediates (MG-REQ-0526).
pub(crate) const INTERMEDIATE_SCHEMA: &str = "intermediate";
/// The table of that schema with one row per stored intermediate (MG-REQ-0526.2).
pub(crate) const STORED_TABLE: &str = "mergus_stored";
/// Whether the catalog bound first holds, in the schema bound second, the table bound third.
pub(crate) const HAS_TABLE: &str = "SELECT count(*) AS found FROM duckdb_tables() \
                                    WHERE database_name = ? AND schema_name = ? AND table_name = ?";

/// `table` of the schema `intermediate` of the catalog `alias`, quoted.
pub(crate) fn intermediate(alias: &str, table: &str) -> String {
    let schema = quote_identifier(INTERMEDIATE_SCHEMA);
    let (alias, table) = (quote_identifier(alias), quote_identifier(table));
    format!("{alias}.{schema}.{table}")
}

/// The statements that create the schema `intermediate` of the catalog `alias` and its table
/// `mergus_stored` when they do not exist.
pub(crate) fn create_stored(alias: &str) -> [String; 2] {
    let schema = quote_identifier(INTERMEDIATE_SCHEMA);
    let stored = intermediate(alias, STORED_TABLE);
    let alias = quote_identifier(alias);
    [
        // sql: identifiers quoted by quote_identifier
        format!("CREATE SCHEMA IF NOT EXISTS {alias}.{schema}"),
        format!(
            // sql: identifiers quoted by quote_identifier
            "CREATE TABLE IF NOT EXISTS {stored} (physical VARCHAR, model VARCHAR, \
             fingerprint VARCHAR, environment VARCHAR, written_at TIMESTAMPTZ, \
             used_at TIMESTAMPTZ)"
        ),
    ]
}

/// The query of the rows of `mergus_stored`, its times in microseconds since the epoch.
pub(crate) fn stored_rows(alias: &str) -> String {
    let stored = intermediate(alias, STORED_TABLE);
    format!(
        // sql: identifiers quoted by quote_identifier
        "SELECT physical, model, fingerprint, environment, epoch_us(written_at) AS written, \
         epoch_us(used_at) AS used FROM {stored} ORDER BY physical"
    )
}

/// The query of the environment in the row of the table bound first.
pub(crate) fn stored_environment(alias: &str) -> String {
    let stored = intermediate(alias, STORED_TABLE);
    // sql: identifiers quoted by quote_identifier
    format!("SELECT environment FROM {stored} WHERE physical = ?")
}

/// The statement that deletes the row of the table bound first.
pub(crate) fn delete_stored(alias: &str) -> String {
    let stored = intermediate(alias, STORED_TABLE);
    // sql: identifiers quoted by quote_identifier
    format!("DELETE FROM {stored} WHERE physical = ?")
}

/// The statement that inserts a row of `mergus_stored`, its columns bound in order.
pub(crate) fn insert_stored(alias: &str) -> String {
    let stored = intermediate(alias, STORED_TABLE);
    format!(
        // sql: identifiers quoted by quote_identifier
        "INSERT INTO {stored} VALUES (?, ?, ?, ?, CAST(? AS TIMESTAMPTZ), CAST(? AS TIMESTAMPTZ))"
    )
}

/// The statement that sets `used_at` to the time bound first in the row of the table bound
/// second.
pub(crate) fn use_stored(alias: &str) -> String {
    let stored = intermediate(alias, STORED_TABLE);
    // sql: identifiers quoted by quote_identifier
    format!("UPDATE {stored} SET used_at = CAST(? AS TIMESTAMPTZ) WHERE physical = ?")
}

/// The statement that drops `target` when it exists.
pub(crate) fn drop_table(target: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("DROP TABLE IF EXISTS {target}")
}

/// The statement that creates `target` with the columns and the rows of `stage`.
pub(crate) fn create_filled(target: &str, stage: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("CREATE TABLE {target} AS SELECT * FROM {stage}")
}

/// The query of every row of `target`.
pub(crate) fn read_all(target: &str) -> String {
    // sql: identifiers quoted by quote_identifier
    format!("SELECT * FROM {target}")
}
