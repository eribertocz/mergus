//! MG-REQ-0517.1 on the real DuckDB: a segment attaches the sources it reads in place
//! read-only and reads each table as `raw.<name>`, whatever the name it is attached as.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use arrow::ipc::reader::FileReader;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{CancelToken, Database, DatabaseLocation, FileSystem, PortError, Random};

/// A new, empty directory under the target directory of the tests.
#[cfg(test)]
fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-in-place-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

/// A DuckDB file at `path`, made by `create`.
#[cfg(test)]
fn duckdb_file(database: &RealDatabase, path: &Path, create: &str) {
    let mut file = database
        .connect(&DatabaseLocation::File(path.to_path_buf()))
        .unwrap();
    file.execute(create, &[]).unwrap();
}

/// The segment of `sql`, reading the files `files` in place as `in_place`, its output an
/// Arrow IPC file under `dir`.
#[cfg(test)]
fn segment(
    dir: &Path,
    sql: &str,
    files: Vec<(String, PathBuf)>,
    in_place: Vec<(String, String, String)>,
) -> Segment {
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
    Segment {
        sql: sql.to_owned(),
        params: Vec::new(),
        macros: Vec::new(),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: files,
        postgres: Vec::new(),
        in_place,
        inputs: Vec::new(),
        output: Table {
            name: "ids".to_owned(),
            schema,
            boundary: Boundary {
                transport: Transport::SharedMemory,
                path: dir.join("ids.arrow"),
            },
        },
    }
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
fn mg_req_0517_source_read_in_place_as_its_raw_name() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let (erp, lake) = (dir.join("erp.duckdb"), dir.join("lake.duckdb"));
    duckdb_file(
        &database,
        &erp,
        "CREATE TABLE sales AS SELECT * FROM (VALUES (1), (2)) t(id)",
    );
    let codes = "CREATE TABLE seed__codes AS SELECT * FROM (VALUES (2), (3)) t(id)";
    duckdb_file(&database, &lake, codes);
    let files = vec![
        ("erp".to_owned(), erp.clone()),
        ("lake".to_owned(), lake.clone()),
    ];
    let in_place = vec![
        (
            "erp__sales".to_owned(),
            "erp".to_owned(),
            "sales".to_owned(),
        ),
        (
            "seed__codes".to_owned(),
            "lake".to_owned(),
            "seed__codes".to_owned(),
        ),
    ];
    let sql = "SELECT id FROM raw.erp__sales UNION ALL SELECT id FROM raw.seed__codes ORDER BY id";
    let segment = segment(&dir, sql, files, in_place);
    run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap();
    assert_eq!(ids(&dir.join("ids.arrow")), [1, 2, 2, 3]);

    // The sources are attached read-only: the session cannot write to them.
    let write = "INSERT INTO erp.sales VALUES (9) RETURNING id";
    let segment = self::segment(&dir, write, vec![("erp".to_owned(), erp)], Vec::new());
    assert!(run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).is_err());
}

#[test]
fn a_source_that_cannot_be_attached_is_named_with_the_kind_only() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let missing = dir.join("missing").join("erp.duckdb");
    let segment = segment(
        &dir,
        "SELECT 1::BIGINT AS id",
        vec![("erp".to_owned(), missing)],
        Vec::new(),
    );
    let error = run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap_err();
    let EngineError::Port(PortError::Failed(message)) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(
        message,
        "source `erp` cannot be attached read-only: the connection failed"
    );
}

#[test]
fn a_catalog_that_cannot_be_attached_is_named_without_its_connection() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let mut segment = segment(&dir, "SELECT 1::BIGINT AS id", Vec::new(), Vec::new());
    segment.catalogs = vec![mergus_ports::DuckLakeCatalog {
        alias: "raw".to_owned(),
        metadata: "postgres:host=nowhere.invalid password=hunter2".to_owned(),
        data_path: dir.join("data").display().to_string(),
    }];
    let error = run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap_err();
    let message = error.to_string();
    assert!(
        message.starts_with("catalog `raw` cannot be attached read-only: "),
        "{message}"
    );
    assert!(!message.contains("hunter2"), "{message}");
}
