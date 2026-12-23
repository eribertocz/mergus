//! MG-REQ-1053.2: DuckDB's temporary directory and the Python child's `TMPDIR` are the run's
//! scratch directory, created readable and writable only by the running user and removed
//! when the run ends; one a crashed run left is removed by the next run. The real file
//! system's mode `0700` and DuckDB's spilling are tested in `mergus-ports`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_cycle::{Executed, Run};
use mergus_ports::real::{RealDatabase, RealEnvironment};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SqlText,
    sql,
};
use mergus_publish::scratch_dir;
use mergus_sim::SimFileSystem;

/// A file system that records the directories it creates private.
#[cfg(test)]
#[derive(Default)]
struct Recording {
    files: SimFileSystem,
    private: Mutex<Vec<PathBuf>>,
}

#[cfg(test)]
impl FileSystem for Recording {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.files.read(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write(path, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_dir_all(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.create_dir_all(path)
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        self.private.lock().unwrap().push(path.to_path_buf());
        self.files.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.files.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.files.exists(path)
    }
}

/// The one text value of `sql`.
#[cfg(test)]
fn text(connection: &mut dyn DatabaseConnection, sql: &SqlText) -> String {
    let batches = connection.query_arrow(sql, &[]).unwrap();
    let column = arrow::array::cast::as_string_array(batches[0].column(0));
    column.value(0).to_owned()
}

#[test]
fn mg_req_1053_spill_files_private_and_deleted() {
    let files = Recording::default();
    let root = Path::new("/project");
    let crashed = scratch_dir(root, "crashed");
    files.create_dir_all(&crashed).unwrap();
    files
        .write(&crashed.join("duckdb_temp_storage-0.tmp"), b"spilled")
        .unwrap();

    let run = Run::begin(&files, root, "run1", CancelToken::new()).unwrap();
    assert!(
        !files.exists(&crashed).unwrap(),
        "a crashed run's directory is removed"
    );
    let scratch = run.scratch().to_path_buf();
    assert_eq!(scratch, scratch_dir(root, "run1"));
    assert_eq!(*files.private.lock().unwrap(), vec![scratch.clone()]);

    // DuckDB's temporary directory is the scratch directory.
    let database = RealDatabase::new(Path::new("/nonexistent"))
        .spilling_to(&scratch)
        .unwrap();
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let temp = text(
        connection.as_mut(),
        &sql!("SELECT current_setting('temp_directory')::VARCHAR"),
    );
    assert_eq!(Path::new(&temp), scratch);
    drop(connection);

    // The Python child's temporary directory is the same one.
    let work_dir = scratch.display().to_string();
    let command = mergus_security::python_command("python3", &[], &work_dir, &RealEnvironment);
    let tmpdir = command.env.iter().find(|(name, _)| name == "TMPDIR");
    assert_eq!(
        tmpdir.map(|(_, value)| value.as_str()),
        Some(work_dir.as_str())
    );

    // The run removes it with its content when it ends, here cancelled.
    files
        .write(&scratch.join("duckdb_temp_storage-1.tmp"), b"spilled")
        .unwrap();
    let report = run.finish(Ok(Executed::Cancelled));
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(!files.exists(&scratch).unwrap());
}
