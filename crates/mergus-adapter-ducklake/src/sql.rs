//! The SQL text of the adapter. Values are always bound; identifiers are quoted by
//! [`quote_identifier`] (MG-REQ-0007).

mod stored;

use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use mergus_ports::types::duckdb_type;
use mergus_ports::{SqlText, quote_identifier, quote_qualified, sql};

use crate::DuckLakeError;

pub(crate) use stored::{
    HAS_TABLE, HAS_VIEW, INTERMEDIATE, PUBLICATION, STORED, create_publication, create_stored,
    delete_publication, delete_stored, drop_table, insert_publication, insert_stored, publication,
    read_all, stored_environments, stored_rows, withdraw_publication,
};

/// The scalar Arrow types the adapter stores exactly: the ones a run carries (MG-REQ-0604), by the
/// one table of types, every instant with a time zone in UTC, and every decimal DuckDB stores, of
/// precision 1 to 38. A list, a struct or a map of them is stored exactly too.
pub(crate) fn exact_types() -> Vec<DataType> {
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
    let all = FIXED.into_iter().chain(instants).chain(decimals);
    all.filter(|data_type| storage_type(&Field::new("", data_type.clone(), true)).is_some())
        .collect()
}

/// The DuckDB type the adapter stores the column `field` as, `None` for one it does not store
/// exactly. An instant is stored without the zone it is shown in.
#[must_use]
pub fn storage_type(field: &Field) -> Option<SqlText> {
    duckdb_type(field)
}

/// `data_type`, an instant with a time zone in UTC, as the adapter gives it back.
#[must_use]
pub fn in_utc(data_type: &DataType) -> DataType {
    match data_type {
        DataType::Timestamp(unit, Some(_)) => DataType::Timestamp(*unit, Some(UTC.into())),
        other => other.clone(),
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
pub(crate) const SNAPSHOT_EXISTS: SqlText =
    sql!("SELECT count(*) AS found FROM ducklake_snapshots(?) WHERE snapshot_id = ?");
/// The newest snapshot of the catalog bound first.
pub(crate) const LATEST: SqlText =
    sql!("SELECT max(snapshot_id) AS snapshot_id FROM ducklake_snapshots(?)");
/// The count, at most one, of the rows of the table of the catalog bound first, in its schema
/// bound second, named third, that the snapshots from the fourth to the fifth changed.
pub(crate) const CHANGES: SqlText = sql!(
    "SELECT count(*) AS changes FROM (SELECT 1 FROM \
     ducklake_table_changes(?, ?, ?, ?, ?) LIMIT 1)"
);
/// The last snapshot that the connection committed in the catalog bound first.
pub(crate) const COMMITTED: SqlText =
    sql!("SELECT CAST(id AS BIGINT) AS id FROM ducklake_last_committed_snapshot(?)");
/// Every snapshot of the catalog bound first, with its time in microseconds since the epoch.
pub(crate) const SNAPSHOTS: SqlText = sql!(
    "SELECT snapshot_id, epoch_us(snapshot_time) AS micros \
                                    FROM ducklake_snapshots(?) ORDER BY snapshot_id"
);
/// The statement that says of the open transaction on the catalog `alias` who asked for it, bound
/// first, what it did, second, and what else its version keeps, third (MG-REQ-0552.1).
pub(crate) fn sign(alias: &str) -> SqlText {
    sql!(
        "CALL {alias}.set_commit_message(?, ?, extra_info => ?)",
        alias = quote_identifier(alias)
    )
}
/// Expires one snapshot of a catalog.
pub(crate) const EXPIRE: SqlText = sql!("CALL ducklake_expire_snapshots(?, versions => [?])");
/// Deletes the files of expired snapshots of a catalog.
pub(crate) const CLEANUP: SqlText = sql!("CALL ducklake_cleanup_old_files(?, cleanup_all => true)");
/// The query whether the store whose own tables are `tables` holds, in the schema bound first,
/// a table named as bound second at the snapshot bound third and fourth: read from them, since
/// `ducklake_table_info` lists the tables of the current snapshot only.
pub(crate) fn table_exists(tables: &SqlText) -> SqlText {
    sql!(
        "SELECT count(*) AS found FROM {tables}.ducklake_table AS t \
         JOIN {tables}.ducklake_schema AS s \
         ON s.schema_id = t.schema_id \
         WHERE s.schema_name = ? AND t.table_name = ? \
         AND t.begin_snapshot <= ? AND (t.end_snapshot IS NULL OR t.end_snapshot > ?)",
        tables
    )
}

/// The bytes of the data files and delete files of the table bound second, of the catalog
/// bound first and the schema bound fourth, at the snapshot bound third.
pub(crate) const FILE_BYTES: SqlText = sql!(
    "SELECT CAST(coalesce(sum(data_file_size_bytes), 0) \
                                     + coalesce(sum(delete_file_size_bytes), 0) AS BIGINT) AS bytes \
                                     FROM ducklake_list_files(?, ?, snapshot_version => ?, schema => ?)"
);
pub(crate) const BEGIN: SqlText = sql!("BEGIN TRANSACTION");
pub(crate) const COMMIT: SqlText = sql!("COMMIT");
pub(crate) const ROLLBACK: SqlText = sql!("ROLLBACK");

/// The statement that creates the staging table `stage` with the columns of `schema`.
///
/// # Errors
///
/// Fails with [`DuckLakeError::UnsupportedType`] for a column of a type not stored exactly.
pub(crate) fn create_stage(stage: &str, schema: &Schema) -> Result<SqlText, DuckLakeError> {
    let mut columns = Vec::new();
    for field in schema.fields() {
        let duckdb_type = storage_type(field).ok_or_else(|| DuckLakeError::UnsupportedType {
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

/// The query of the different values of `column` in `target` at the snapshot bound.
pub(crate) fn distinct(target: &SqlText, column: &str) -> SqlText {
    let column = quote_identifier(column);
    sql!(
        "SELECT DISTINCT {column} FROM {target} AT (VERSION => ?)",
        column,
        target
    )
}

/// The schema and the name of `table`, `<schema>.<name>`; one with no schema is in `main`.
#[must_use]
pub fn parts(table: &str) -> (&str, &str) {
    table.split_once('.').unwrap_or(("main", table))
}

/// `table`, `<schema>.<name>`, of the catalog `alias`, quoted.
#[must_use]
pub fn qualified(alias: &str, table: &str) -> SqlText {
    let (schema, name) = parts(table);
    quote_qualified(&[alias, schema, name])
}

/// The statement that makes the schema `schema` of the catalog `alias` when it is missing.
pub(crate) fn create_schema(alias: &str, schema: &str) -> SqlText {
    let schema = quote_qualified(&[alias, schema]);
    sql!("CREATE SCHEMA IF NOT EXISTS {schema}", schema)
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
/// Fails with [`DuckLakeError::UnsupportedType`] for a column of a type not stored exactly.
pub(crate) fn add_column(target: &SqlText, field: &Field) -> Result<SqlText, DuckLakeError> {
    let duckdb_type = storage_type(field).ok_or_else(|| DuckLakeError::UnsupportedType {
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

/// The schema that [`empty_schema`] creates and drops.
const EMPTY_SCHEMA: &str = "mergus_snapshot";

/// The statements that make a snapshot of the catalog `alias` without changing a table: they
/// create an empty schema and drop it, after one that an interrupted run left.
pub(crate) fn empty_schema(alias: &str) -> [SqlText; 3] {
    let schema = quote_qualified(&[alias, EMPTY_SCHEMA]);
    [
        sql!("DROP SCHEMA IF EXISTS {schema}", schema),
        sql!("CREATE SCHEMA {schema}", schema),
        sql!("DROP SCHEMA {schema}", schema),
    ]
}
