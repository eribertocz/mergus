//! MG-REQ-0517.1 on the real DuckDB: a segment attaches the sources it reads in place
//! read-only and reads each table by the name of its view, whatever the name it is attached as.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::{DataType, Field, Int64Type, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, View, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{CancelToken, Database, DatabaseLocation, FileSystem, SqlText, sql};

/// A new, empty directory under the target directory of the tests.
#[cfg(test)]
fn scratch() -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-in-place")
}

/// A DuckDB file at `path`, made by `create`.
#[cfg(test)]
fn duckdb_file(database: &RealDatabase, path: &Path, create: &SqlText) {
    let mut file = database
        .connect(&DatabaseLocation::File(path.to_path_buf()))
        .unwrap();
    file.execute(create, &[]).unwrap();
}

/// The segment of `sql`, reading the files `files` in place through `views`, its output an
/// Arrow IPC file under `dir`.
#[cfg(test)]
fn segment(
    dir: &Path,
    sql: &str,
    files: Vec<(String, PathBuf, String)>,
    views: Vec<View>,
) -> Segment {
    Segment {
        sql: SqlText::external(sql),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: files,
        postgres: Vec::new(),
        views,
        inputs: Vec::new(),
        output: Table {
            name: "ids".to_owned(),
            schema: ids_schema(),
            boundary: Boundary {
                transport: Transport::SharedMemory,
                path: dir.join("ids.arrow"),
            },
        },
    }
}

/// The DuckDB file at `path`, attached under its file stem `stem` and named after it.
#[cfg(test)]
fn file(stem: &str, path: PathBuf) -> (String, PathBuf, String) {
    (stem.to_owned(), path, format!("`{stem}`"))
}

/// The column `id` of the table at `place`, read as `name`.
#[cfg(test)]
fn view(name: &str, place: &[&str]) -> View {
    let place = place.iter().map(|part| (*part).to_owned());
    View {
        named: std::collections::BTreeMap::new(),
        name: name.to_owned(),
        place: place.collect(),
        columns: ids_schema(),
    }
}

#[cfg(test)]
fn ids_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]))
}

#[cfg(test)]
fn ids(path: &Path) -> Vec<i64> {
    let bytes = RealFileSystem.read(path).unwrap();
    let reader = FileReader::try_new(std::io::Cursor::new(bytes), None).unwrap();
    let batches: Vec<RecordBatch> = reader.map(Result::unwrap).collect();
    batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_primitive::<Int64Type>()
                .values()
                .to_vec()
        })
        .collect()
}

#[test]
fn mg_req_0388_a_table_is_read_by_the_name_of_its_view() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let (erp, lake) = (dir.join("erp.duckdb"), dir.join("lake.duckdb"));
    duckdb_file(
        &database,
        &erp,
        &sql!("CREATE TABLE sales AS SELECT * FROM (VALUES (1), (2)) t(id)"),
    );
    let codes = sql!("CREATE TABLE seed__codes AS SELECT * FROM (VALUES (2), (3)) t(id)");
    duckdb_file(&database, &lake, &codes);
    let files = vec![
        file("erp", erp.clone()),
        ("lake".to_owned(), lake.clone(), "`lake`".to_owned()),
    ];
    let views = vec![
        view("sales", &["erp", "sales"]),
        view("Los códigos", &["lake", "main", "seed__codes"]),
    ];
    let sql = "SELECT id FROM sales UNION ALL SELECT id FROM \"los códigos\" ORDER BY id";
    let segment = segment(&dir, sql, files, views);
    run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap();
    assert_eq!(ids(&dir.join("ids.arrow")), [1, 2, 2, 3]);

    // Of a table, the SQL sees the columns of the view alone.
    let sql = "SELECT rowid AS id FROM sales";
    let hidden = self::segment(
        &dir,
        sql,
        vec![file("erp", erp.clone())],
        vec![view("sales", &["erp", "sales"])],
    );
    let error = run_segment(&database, &RealFileSystem, &hidden, &CancelToken::new()).unwrap_err();
    assert_eq!(error.code(), Some("MG-0708"), "{error}");

    // The sources are attached read-only: the session cannot write to them.
    let write = "INSERT INTO erp.sales VALUES (9) RETURNING id";
    let segment = self::segment(&dir, write, vec![file("erp", erp)], Vec::new());
    assert!(run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).is_err());
}

#[test]
fn files_with_the_same_stem_are_attached_under_their_aliases() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let (east, west) = (dir.join("east"), dir.join("west"));
    RealFileSystem.create_dir_all(&east).unwrap();
    RealFileSystem.create_dir_all(&west).unwrap();
    let (east, west) = (east.join("raw.duckdb"), west.join("raw.duckdb"));
    duckdb_file(
        &database,
        &east,
        &sql!("CREATE TABLE sales AS SELECT 1::BIGINT AS id"),
    );
    duckdb_file(
        &database,
        &west,
        &sql!("CREATE TABLE sales AS SELECT 2::BIGINT AS id"),
    );
    let files = vec![
        ("a_east".to_owned(), east, "`east`".to_owned()),
        ("a_west".to_owned(), west, "`west`".to_owned()),
    ];
    let views = vec![
        view("east", &["a_east", "sales"]),
        view("west", &["a_west", "sales"]),
    ];
    let sql = "SELECT id FROM east UNION ALL SELECT id FROM west ORDER BY id";
    let segment = segment(&dir, sql, files, views);
    run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap();
    assert_eq!(ids(&dir.join("ids.arrow")), [1, 2]);
}

#[test]
fn a_source_that_cannot_be_attached_is_named_with_the_kind_only() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let missing = dir.join("missing").join("erp.duckdb");
    let segment = segment(
        &dir,
        "SELECT 1::BIGINT AS id",
        vec![("mergus_source_erp".to_owned(), missing, "`erp`".to_owned())],
        Vec::new(),
    );
    let error = run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap_err();
    assert!(
        matches!(&error, EngineError::DuckDbFileNotAttached { name, .. } if name == "`erp`"),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "source `erp` cannot be attached read-only: the connection failed"
    );
}

#[test]
fn a_catalog_that_cannot_be_attached_is_named_without_its_connection() {
    let dir = scratch();
    // The attach loads extensions, which Windows cannot delete while the process lives, so their
    // cache has a fixed name and stays.
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mergus-in-place-cache");
    let database = RealDatabase::new(&cache);
    let mut segment = segment(&dir, "SELECT 1::BIGINT AS id", Vec::new(), Vec::new());
    segment.catalogs = vec![mergus_ports::DuckLakeCatalog {
        alias: "mergus_store".to_owned(),
        metadata: "postgres:host=nowhere.invalid password=hunter2".to_owned(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    }];
    let error = run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap_err();
    let message = error.to_string();
    assert!(
        message.starts_with("catalog `mergus_store` cannot be attached read-only: "),
        "{message}"
    );
    assert!(!message.contains("hunter2"), "{message}");
}
