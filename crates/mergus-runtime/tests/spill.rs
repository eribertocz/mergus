//! MG-REQ-1053.2: DuckDB's temporary directory and the Python child's `TMPDIR` are the run's
//! scratch directory, readable and writable only by the running user, removed when the run
//! ends; one a crashed run left is removed by the next run.

use std::fs;
use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation};
use mergus_runtime::{CancelToken, Executed, Run, scratch_dir};

/// A new, empty project root on the real file system.
fn root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("mergus-spill-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

/// The one text value of `sql`.
fn text(connection: &mut dyn DatabaseConnection, sql: &str) -> String {
    let batches = connection.query_arrow(sql, &[]).unwrap();
    let column = arrow::array::cast::as_string_array(batches[0].column(0));
    column.value(0).to_owned()
}

/// Whether `dir` holds a file, at any depth.
fn holds_a_file(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        path.is_file() || (path.is_dir() && holds_a_file(&path))
    })
}

/// Returns a connection of DuckDB that spilled into the run's scratch directory `scratch`,
/// its temporary directory, under the project at `root`.
fn spills_into(root: &Path, scratch: &Path) -> Box<dyn DatabaseConnection> {
    let database = RealDatabase::new(&root.join("cache"))
        .spilling_to(scratch)
        .unwrap();
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let temp = text(
        connection.as_mut(),
        "SELECT current_setting('temp_directory')::VARCHAR",
    );
    assert_eq!(Path::new(&temp), scratch);
    for sql in [
        "SET memory_limit = '64MB'",
        "SET threads = 1",
        "CREATE TABLE big AS SELECT range AS i, md5(range::VARCHAR) AS h FROM range(3000000)",
    ] {
        connection.execute(sql, &[]).unwrap();
    }
    let sorted = text(
        connection.as_mut(),
        "SELECT max(h)::VARCHAR FROM (SELECT h FROM big ORDER BY h)",
    );
    assert!(!sorted.is_empty());
    assert!(
        holds_a_file(&scratch),
        "DuckDB spilled into the scratch dir"
    );

    connection
}

#[test]
fn mg_req_1053_spill_files_private_and_deleted() {
    let root = root();
    let crashed = scratch_dir(&root, "crashed");
    fs::create_dir_all(&crashed).unwrap();
    fs::write(crashed.join("duckdb_temp_storage-0.tmp"), b"spilled").unwrap();

    let run = Run::begin(&RealFileSystem, &root, "run1", CancelToken::new()).unwrap();
    assert!(!crashed.exists(), "a crashed run's directory is removed");
    let scratch = run.scratch().to_path_buf();
    assert_eq!(scratch, scratch_dir(&root, "run1"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&scratch).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{mode:o}");
    }

    let connection = spills_into(&root, &scratch);

    // The Python child's temporary directory is the same one.
    let work_dir = scratch.display().to_string();
    let command = mergus_security::python_command("python3", &[], &work_dir, &RealEnvironment);
    let tmpdir = command.env.iter().find(|(name, _)| name == "TMPDIR");
    assert_eq!(
        tmpdir.map(|(_, value)| value.as_str()),
        Some(work_dir.as_str())
    );

    // The run removes it with its content when it ends, here cancelled.
    drop(connection);
    let report = run.finish(Ok(Executed::Cancelled));
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(!scratch.exists());
    fs::remove_dir_all(&root).unwrap();
}
