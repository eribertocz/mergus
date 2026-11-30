//! The real engines the pairs run on, and the scratch directories they write in.

use std::io::Cursor;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_engine_polars::child_environment;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealPython, RealRandom};
use mergus_ports::{Environment, FileSystem, Python, Random};

/// The real DuckDB, and whether a missing engine fails the test (in CI) or skips its pair.
pub struct Real {
    pub database: RealDatabase,
    pub in_ci: bool,
}

impl Real {
    /// The real DuckDB, its extensions in the user cache. `None` when there is no user cache
    /// directory and `CI` is unset.
    pub fn find() -> Option<Self> {
        let in_ci = RealEnvironment.var("CI").is_some();
        let Some(cache_dir) = RealEnvironment.cache_dir() else {
            assert!(!in_ci, "no user cache directory in CI");
            eprintln!("skipped outside CI: no user cache directory for DuckDB's extensions");
            return None;
        };
        Some(Self {
            database: RealDatabase::new(&cache_dir),
            in_ci,
        })
    }

    /// The Python of a project at `root` whose run works in `work_dir`, with the child
    /// environment of the run. `None` when it cannot import `polars` and `CI` is unset.
    pub fn python(&self, root: &Path, work_dir: &Path) -> Option<RealPython> {
        let env = child_environment(&work_dir.display().to_string(), &RealEnvironment);
        let python = match RealPython::locate(None, root, env) {
            Ok(python) => python,
            Err(error) => {
                assert!(!self.in_ci, "no Python interpreter in CI: {error}");
                eprintln!("skipped outside CI: no Python interpreter: {error}");
                return None;
            }
        };
        let check = python
            .run("import site\nsite.main()\nimport polars\n", &[], root)
            .unwrap();
        if check.code == Some(0) {
            return Some(python);
        }
        let stderr = String::from_utf8_lossy(&check.stderr);
        assert!(
            !self.in_ci,
            "the Python of CI cannot import polars: {stderr}"
        );
        eprintln!("skipped outside CI: the Python found cannot import polars: {stderr}");
        None
    }
}

/// A scratch directory, removed when dropped unless the test is failing, so that a failure
/// leaves its files to look at.
pub struct Scratch(PathBuf);

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = RealFileSystem.remove_dir_all(&self.0);
        }
    }
}

/// A new, empty directory for the pair `name`, under the target directory of the tests.
pub fn scratch(name: &str) -> Scratch {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-differential-{name}-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    Scratch(dir)
}

/// Writes `contents` at `path`, creating its parents.
pub fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// Writes `batches` of `schema` as the Arrow IPC file at `path`.
pub fn write_ipc(path: &Path, schema: &SchemaRef, batches: &[RecordBatch]) {
    let mut bytes = Vec::new();
    let mut writer = FileWriter::try_new(&mut bytes, schema).unwrap();
    for batch in batches {
        writer.write(batch).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    RealFileSystem.write(path, &bytes).unwrap();
}

/// The schema and the batches of the Arrow IPC file at `path`.
pub fn read_ipc(path: &Path) -> (SchemaRef, Vec<RecordBatch>) {
    let bytes = RealFileSystem.read(path).unwrap();
    let reader = FileReader::try_new(Cursor::new(bytes), None).unwrap();
    let schema = reader.schema();
    (schema, reader.map(Result::unwrap).collect())
}
