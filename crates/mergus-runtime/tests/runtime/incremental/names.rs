//! MG-REQ-0305.1: a database table whose key and incremental column are named as the table
//! gives them, with spaces, letter case and accents, validates, loads, loads again
//! incrementally and resumes, read by the real DuckDB from a file.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{Database, DatabaseLocation, FileSystem, Random, SqlText, SqlValue, sql};
use mergus_project::{Source, read_configuration};
use mergus_runtime::LoadOutcome;
use mergus_sim::SimFileSystem;
use mergus_source::{AttachedSource, attach_duckdb_file, check_sources, declared_tables};

use crate::incremental::fixture::{DAY_ONE, HOUR};
use crate::incremental::world::{World, texts};

/// The source file: the key and the incremental column as the table names them.
const SOURCE: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\
                      \n[tables.sales]\nkey = \"Sale ID\"\nincremental = \"Fecha Modificación\"\n\
                      deletes = \"none\"\n";

#[test]
fn mg_req_0305_column_names_as_the_table_gives_them() {
    let source = validated();
    let table = declared_tables(&source).remove(0);
    assert_eq!(table.key, ["Sale ID"]);
    assert_eq!(table.incremental.as_deref(), Some("Fecha Modificación"));
    let file = DuckDbFile::new();
    let mut world = World::new();
    file.insert(&[(1, 10, 8), (2, 20, 9), (3, 30, 10)]);
    let first = load(&mut world, &file, &source, &table, None, None).unwrap();
    assert_eq!(first.watermark.as_deref(), Some("2026-01-01 10:00:00"));
    assert_eq!(ids(&world), ["1", "2", "3"]);

    // Row 3 changes and row 4 is new: the second load reads from `10:00 − 1h`.
    file.insert(&[(4, 40, 11)]);
    file.execute(
        &sql!("UPDATE sales SET amount = 31, \"Fecha Modificación\" = ? WHERE \"Sale ID\" = 3"),
        &[SqlValue::Text("2026-01-01 11:00:00".to_owned())],
    );
    let second = load(&mut world, &file, &source, &table, None, None).unwrap();
    assert_eq!(second.watermark.as_deref(), Some("2026-01-01 11:00:00"));
    assert_eq!(ids(&world), ["1", "2", "3", "4"]);
    assert_eq!(
        texts(&world.registry(), "mode"),
        [Some("full".to_owned()), Some("incremental".to_owned())]
    );

    // A load by chunks of one row crashes after its first chunk, then resumes after its key.
    file.insert(&[(5, 50, 12), (6, 60, 12), (7, 70, 12)]);
    load(&mut world, &file, &source, &table, Some(1), Some(1)).unwrap_err();
    let resumed = load(&mut world, &file, &source, &table, Some(1), None).unwrap();
    assert!(resumed.resumed);
    assert_eq!(resumed.watermark.as_deref(), Some("2026-01-01 12:00:00"));
    assert_eq!(ids(&world), ["1", "2", "3", "4", "5", "6", "7"]);
    let current = world.raw.latest("erp__sales");
    assert!(current.column_by_name("Fecha Modificación").is_some());
}

/// The source `erp` of a project holding [`SOURCE`], read and checked as `validate` does.
#[cfg(test)]
fn validated() -> Source {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    files.create_dir_all(&root.join("sources")).unwrap();
    files
        .write(&root.join("project.toml"), b"name = \"sales\"\n")
        .unwrap();
    files
        .write(&root.join("sources/erp.toml"), SOURCE.as_bytes())
        .unwrap();
    let configuration = read_configuration(&files, root).unwrap();
    let problems = check_sources(&files, root, &configuration).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    configuration.sources[0].clone()
}

/// The sorted `Sale ID` of the current rows of `sales`.
#[cfg(test)]
fn ids(world: &World) -> Vec<String> {
    let current = world.raw.latest("erp__sales");
    let mut ids: Vec<String> = texts(&current, "Sale ID").into_iter().flatten().collect();
    ids.sort();
    ids
}

/// Loads `table` from `file`, attached afresh, by chunks of `chunk` rows, crashing after
/// `crash` commits.
#[cfg(test)]
fn load(
    world: &mut World,
    file: &DuckDbFile,
    source: &Source,
    table: &mergus_source::DeclaredTable,
    chunk: Option<u32>,
    crash: Option<usize>,
) -> Result<LoadOutcome, mergus_runtime::LoadError> {
    let mut attached: AttachedSource =
        attach_duckdb_file(&file.database, "erp", &file.path).unwrap();
    world.load(&mut attached, source, table, chunk, crash)
}

/// The DuckDB file `erp.duckdb` of the source, holding the table `sales`.
#[cfg(test)]
struct DuckDbFile {
    database: RealDatabase,
    path: PathBuf,
}

#[cfg(test)]
impl DuckDbFile {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "mergus-column-names-{:016x}",
            RealRandom::new().next_u64()
        ));
        RealFileSystem.create_dir_all(&root).unwrap();
        let file = Self {
            database: RealDatabase::new(&root.join("cache")),
            path: root.join("erp.duckdb"),
        };
        file.execute(
            &sql!(
                "CREATE TABLE sales (\"Sale ID\" BIGINT, amount BIGINT, \
             \"Fecha Modificación\" TIMESTAMP)"
            ),
            &[],
        );
        file
    }

    /// Runs `sql` with `params` on the file, in a connection closed before it returns.
    fn execute(&self, sql: &SqlText, params: &[SqlValue]) {
        let mut connection = self
            .database
            .connect(&DatabaseLocation::File(self.path.clone()))
            .unwrap();
        connection.execute(sql, params).unwrap();
    }

    /// Inserts `(id, amount, hour)` rows, `hour` hours after 2026-01-01.
    fn insert(&self, rows: &[(i64, i64, i64)]) {
        for (id, amount, hour) in rows {
            let at = DAY_ONE + hour * HOUR;
            self.execute(
                &sql!("INSERT INTO sales VALUES (?, ?, make_timestamp(?))"),
                &[
                    SqlValue::Integer(*id),
                    SqlValue::Integer(*amount),
                    SqlValue::Integer(at),
                ],
            );
        }
    }
}
