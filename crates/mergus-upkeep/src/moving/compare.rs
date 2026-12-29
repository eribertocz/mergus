//! What was copied is the same: every row of every table of both, and every table of the store read
//! through DuckLake (MG-REQ-0535.2).

use mergus_contracts::text;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, SqlText, quote_identifier,
    quote_qualified, sql,
};

use super::place::{Part, Side};
use super::query::{number, texts};
use super::{MoveError, failed};

/// Compares every table of the two parts, whole.
pub(super) fn parts(
    session: &mut dyn DatabaseConnection,
    (from, to): (&Part, &Part),
) -> Result<(), MoveError> {
    let there = to.tables(session)?;
    for table in from.tables(session)? {
        let differs = || MoveError::Differs {
            what: format!("{}.{table}", to.shown),
        };
        if !there.contains(&table) {
            return Err(differs());
        }
        // The two kinds keep the same value in different types: both are read with those of the
        // new one, whose columns the old one has too.
        let (old, new) = (from.table(&table), to.table(&table));
        let columns = columns(session, to, &table)?;
        let (read_old, read_new) = (reading(&columns, &old), reading(&columns, &new));
        let count = |of: &SqlText| sql!("SELECT count(*) FROM {of}", of);
        if number(session, &count(&old))? != number(session, &count(&new))? {
            return Err(differs());
        }
        let missing = sql!(
            "SELECT count(*) FROM (({read_old} EXCEPT ALL {read_new}) \
             UNION ALL ({read_new} EXCEPT ALL {read_old}))",
            read_old,
            read_new
        );
        if number(session, &missing)? != 0 {
            return Err(differs());
        }
    }
    Ok(())
}

/// The columns of `table` of `part`, each with its type.
fn columns(
    session: &mut dyn DatabaseConnection,
    part: &Part,
    table: &str,
) -> Result<Vec<(String, String)>, MoveError> {
    let query = sql!(
        "SELECT column_name || chr(10) || data_type FROM duckdb_columns() \
         WHERE database_name = ? AND schema_name = ? AND table_name = ? ORDER BY column_index"
    );
    let named = [part.database.as_str(), part.schema.as_str(), table];
    let found = texts(session, &query, &named)?;
    Ok(found
        .iter()
        .filter_map(|column| column.split_once('\n'))
        .map(|(name, kind)| (name.to_owned(), kind.to_owned()))
        .collect())
}

/// The rows of `of`, each of `columns` in its type.
fn reading(columns: &[(String, String)], of: &SqlText) -> SqlText {
    let read = columns.iter().map(|(name, kind)| {
        let name = quote_identifier(name);
        // The kinds the two databases give different types to, both read as one.
        let kind = match kind.as_str() {
            "BOOLEAN" => sql!("BOOLEAN"),
            "DOUBLE" | "FLOAT" => sql!("DOUBLE"),
            "DATE" => sql!("DATE"),
            "BIGINT" | "INTEGER" => sql!("BIGINT"),
            kind if kind.starts_with("TIMESTAMP WITH") => sql!("TIMESTAMPTZ"),
            kind if kind.starts_with("TIMESTAMP") => sql!("TIMESTAMP"),
            _ => sql!("VARCHAR"),
        };
        sql!("CAST({name} AS {kind})", name, kind)
    });
    let read = SqlText::join(read, &sql!(", "));
    sql!("SELECT {read} FROM {of}", read, of)
}

/// Compares the tables, the versions, the files and the rows that DuckLake gives of both stores.
pub(super) fn stores(database: &dyn Database, (from, to): (&Side, &Side)) -> Result<(), MoveError> {
    let (old, new) = (read(database, from)?, read(database, to)?);
    if let Some(what) = old.iter().find(|line| !new.contains(line)) {
        return Err(MoveError::Differs { what: what.clone() });
    }
    match new.iter().find(|line| !old.contains(line)) {
        Some(what) => Err(MoveError::Differs { what: what.clone() }),
        None => Ok(()),
    }
}

/// One line for the versions of the store of `side`, and one for each table with its files and its
/// rows.
fn read(database: &dyn Database, side: &Side) -> Result<Vec<String>, MoveError> {
    let doing = || text!("upkeep-move-to-read-back");
    let catalog = &side.store.catalog;
    let mut session = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(failed(doing()))?;
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    session
        .attach_ducklake(catalog, &access)
        .map_err(failed(doing()))?;
    let session = session.as_mut();
    let alias = [catalog.alias.as_str()];
    let mut lines = texts(
        session,
        &sql!(
            "SELECT 'versions ' || count(*) || ' ' || max(snapshot_id) FROM ducklake_snapshots(?)"
        ),
        &alias,
    )?;
    lines.extend(texts(
        session,
        &sql!(
            "SELECT 'files of ' || table_name || ' ' || table_id || ' ' || file_count || ' ' \
             || file_size_bytes FROM ducklake_table_info(?)"
        ),
        &alias,
    )?);
    let tables = texts(
        session,
        &sql!(
            "SELECT schema_name || chr(10) || table_name FROM duckdb_tables() \
             WHERE database_name = ? ORDER BY ALL"
        ),
        &alias,
    )?;
    for table in tables {
        let (schema, name) = table.split_once('\n').unwrap_or_default();
        let of = quote_qualified(&[alias[0], schema, name]);
        let rows = number(session, &sql!("SELECT count(*) FROM {of}", of))?;
        lines.push(format!("rows of {schema}.{name} {rows}"));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use mergus_ports::real::RealDatabase;
    use mergus_ports::{Database as _, DatabaseLocation, SqlText, quote_literal, sql};

    use super::super::MoveError;
    use super::super::place::Part;
    use super::parts;

    /// The table that `parts` says is not the same, for tables made in schemas `one` and `two`.
    fn differs(statements: &[SqlText]) -> Option<String> {
        let database = RealDatabase::new(std::path::Path::new("unused"));
        let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
        for statement in statements {
            session.execute(statement, &[]).unwrap();
        }
        let part = |schema: &str| Part {
            database: "memory".to_owned(),
            schema: schema.to_owned(),
            shown: "warehouse",
        };
        match parts(session.as_mut(), (&part("one"), &part("two"))) {
            Ok(()) => None,
            Err(MoveError::Differs { what }) => Some(what),
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn mg_req_0535_2_a_copy_that_is_not_the_same_is_named() {
        let made = [
            sql!("CREATE SCHEMA one"),
            sql!("CREATE SCHEMA two"),
            // The two kinds keep a truth and a time in different types.
            sql!("CREATE TABLE one.t AS SELECT 1::BIGINT AS a, 1::BIGINT AS b, NULL::TEXT AS c"),
            sql!("CREATE TABLE two.t AS SELECT 1::BIGINT AS a, true AS b, NULL::TEXT AS c"),
        ];
        assert_eq!(differs(&made), None);
        let then = |statement: SqlText| {
            let mut all = made.to_vec();
            all.push(statement);
            differs(&all)
        };
        let named = Some("warehouse.t".to_owned());
        assert_eq!(then(sql!("UPDATE two.t SET c = ''")), named);
        assert_eq!(then(sql!("INSERT INTO two.t SELECT * FROM two.t")), named);
        assert_eq!(then(sql!("DELETE FROM two.t")), named);
        assert_eq!(then(sql!("DROP TABLE two.t")), named);
    }

    /// Each kind of database keeps a value its own way: it is the same one, and another one is not.
    #[test]
    fn mg_req_0535_2_a_value_is_the_same_in_the_type_of_each_kind() {
        for (kept, kind, value) in [
            ("1", "BOOLEAN", "true"),
            ("1.50", "DOUBLE", "1.5"),
            ("2026-1-2", "DATE", "2026-01-02"),
            ("007", "BIGINT", "7"),
            ("007", "INTEGER", "7"),
            (
                "2026-01-02T03:04:05+05",
                "TIMESTAMP WITH TIME ZONE",
                "2026-01-01 22:04:05+00",
            ),
            ("2026-01-02T03:04:05", "TIMESTAMP", "2026-01-02 03:04:05"),
            ("one", "VARCHAR", "one"),
        ] {
            let (kept, value) = (quote_literal(kept), quote_literal(value));
            let made = [
                sql!("CREATE SCHEMA one"),
                sql!("CREATE SCHEMA two"),
                sql!("CREATE TABLE one.t (a VARCHAR)"),
                sql!(
                    "CREATE TABLE two.t (a {kind})",
                    kind = SqlText::external(kind)
                ),
                sql!("INSERT INTO one.t VALUES ({kept})", kept),
                sql!("INSERT INTO two.t VALUES ({value})", value),
            ];
            assert_eq!(differs(&made), None, "{kind}");
            let mut other = made.to_vec();
            other.push(sql!("UPDATE two.t SET a = NULL"));
            assert_eq!(differs(&other), Some("warehouse.t".to_owned()), "{kind}");
        }
    }
}
