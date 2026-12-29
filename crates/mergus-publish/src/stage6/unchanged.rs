//! Whether a gold table changed between two snapshots (MG-REQ-1209.1): no snapshot after the
//! first, up to the second, inserted or deleted a row of it, inlined rows included.

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::{STORE, schema_and_name};
use mergus_contracts::{Text, text};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue, sql};

/// The count, at most one, of the rows of the table of the catalog bound first, in its schema
/// bound second, named third, that the snapshots from the fourth to the fifth changed.
const CHANGES: SqlText = sql!(
    "SELECT count(*) AS changes FROM (SELECT 1 FROM \
                       ducklake_table_changes(?, ?, ?, ?, ?) LIMIT 1)"
);

/// Whether the gold table `physical` holds at `version` the data it held at `since`.
///
/// # Errors
///
/// Fails, with a message, when a version is not a snapshot or the changes cannot be read.
pub(super) fn unchanged(
    connection: &mut dyn DatabaseConnection,
    physical: &str,
    since: &VersionRef,
    version: &VersionRef,
) -> Result<bool, Text> {
    let snapshot = |version: &VersionRef| {
        version
            .as_str()
            .parse::<i64>()
            .map_err(|_| text!("publish-not-a-snapshot", version = version.as_str()))
    };
    let (since, at) = (snapshot(since)?, snapshot(version)?);
    if at <= since {
        return Ok(true);
    }
    let (schema, name) = schema_and_name(physical);
    let params = [
        SqlValue::Text(STORE.to_owned()),
        SqlValue::Text(schema.to_owned()),
        SqlValue::Text(name.to_owned()),
        SqlValue::Integer(since + 1),
        SqlValue::Integer(at),
    ];
    let batches = connection.query_arrow(&CHANGES, &params).map_err(|error| {
        text!(
            "publish-changes-unreadable",
            physical,
            error = error.text::<Text, _>()
        )
    })?;
    let changes = batches
        .first()
        .and_then(|batch| batch.column(0).as_primitive_opt::<Int64Type>())
        .map(|column| column.value(0))
        .ok_or_else(|| text!("publish-no-changes", physical))?;
    Ok(changes == 0)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use arrow::array::AsArray;
    use arrow::datatypes::Int64Type;
    use mergus_adapter::VersionRef;
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
    use mergus_ports::{
        Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Environment, Extension,
        FileSystem, PortError, SqlText, sql,
    };

    use super::{STORE, unchanged};

    /// The newest snapshot of the store.
    fn snapshot(connection: &mut dyn DatabaseConnection) -> VersionRef {
        let batches = connection
            .query_arrow(
                &sql!("SELECT max(snapshot_id) FROM ducklake_snapshots('mergus_store')"),
                &[],
            )
            .unwrap();
        let id = batches[0].column(0).as_primitive::<Int64Type>().value(0);
        VersionRef::new(id.to_string())
    }

    // size: one table through its versions: unchanged, changed and expired
    /// MG-REQ-1209.1: a table holds at a later snapshot the data it held at an earlier one
    /// until a commit writes it; a commit that writes another table does not change it.
    #[test]
    fn mg_req_1209_table_unchanged_between_snapshots() {
        let in_ci = RealEnvironment.var("CI").is_some();
        let Some(cache) = RealEnvironment.cache_dir() else {
            assert!(!in_ci, "no user cache directory in CI");
            return;
        };
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/ducklake-unchanged");
        let _ = RealFileSystem.remove_dir_all(&root);
        RealFileSystem.create_dir_all(&root.join("data")).unwrap();
        let mut connection = RealDatabase::new(&cache)
            .connect(&DatabaseLocation::InMemory)
            .unwrap();
        match connection.load_extension(Extension::DuckLake) {
            Ok(()) => {}
            Err(error @ PortError::ExtensionUnavailable { .. }) => {
                assert!(!in_ci, "{error}");
                return;
            }
            Err(error) => panic!("{error}"),
        }
        let lake = DuckLakeCatalog {
            alias: STORE.to_owned(),
            metadata: root.join("catalog.ducklake").display().to_string(),
            data_path: format!("{}/", root.join("data").display()),
            encrypted: false,
        };
        connection
            .attach_ducklake(&lake, &mergus_ports::DuckLakeAccess::default())
            .unwrap();
        // The snapshot that `sql` makes.
        let after = |connection: &mut dyn DatabaseConnection, sql: SqlText| {
            connection.execute(&sql, &[]).unwrap();
            snapshot(connection)
        };
        let connection = connection.as_mut();
        let written = after(
            connection,
            sql!("CREATE TABLE mergus_store.t AS SELECT * FROM range(3) AS r(n)"),
        );
        let other = after(
            connection,
            sql!("CREATE TABLE mergus_store.other AS SELECT 1 AS n"),
        );
        assert!(unchanged(connection, "t", &written, &other).unwrap());
        let rewritten = after(connection, sql!("INSERT INTO mergus_store.t VALUES (9)"));
        assert!(!unchanged(connection, "t", &written, &rewritten).unwrap());
        assert!(unchanged(connection, "t", &rewritten, &rewritten).unwrap());
        let deleted = after(connection, sql!("DELETE FROM mergus_store.t WHERE n = 0"));
        assert!(!unchanged(connection, "t", &rewritten, &deleted).unwrap());
    }
}
