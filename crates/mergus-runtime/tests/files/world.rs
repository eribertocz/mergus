//! A project folder on disk, its file source, and the stores of raw and ops in memory.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_adapter::VersionRef;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, FileSystem, Timestamp};
use mergus_project::{ConfigFile, Source};
use mergus_runtime::{FileLoad, FileLoadError, FileOutcome, FilePorts, Stores, load_files};
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::DeclaredTable;
use serde_json::{Value, json};

use crate::memory::Memory;

/// 2026-01-01T12:00:00Z, in seconds since the epoch.
pub const NOON: u64 = 1_767_268_800;

/// The location of the source, relative to the project root.
pub const LOCATION: &str = "data";

/// A project folder holding the files of the source `exports`, and the stores of one world.
pub struct World {
    pub root: PathBuf,
    pub raw: Memory,
    pub ops: Memory,
    pub clock: SimClock,
    pub random: SimRandom,
    pub database: RealDatabase,
}

#[cfg(test)]
impl World {
    /// A world whose project folder is new and empty but for its location.
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("mergus-files-{}-{name}", std::process::id()));
        if root.exists() {
            make_writable(&root);
            std::fs::remove_dir_all(&root).unwrap();
        }
        std::fs::create_dir_all(root.join(LOCATION)).unwrap();
        Self {
            database: RealDatabase::new(&root.join("cache")),
            root,
            raw: Memory::default(),
            ops: Memory::default(),
            clock: SimClock::new(
                1,
                Timestamp::from_unix_nanos(i128::from(NOON) * 1_000_000_000),
                ClockFaults::default(),
            ),
            random: SimRandom::new(7),
        }
    }

    /// The directory the location names.
    pub fn location(&self) -> PathBuf {
        self.root.join(LOCATION)
    }

    /// Writes `contents` to `path` under the location, modified `seconds` after [`NOON`].
    pub fn write(&self, path: &str, contents: &[u8], seconds: u64) {
        let path = self.location().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        self.touch_path(&path, seconds);
    }

    /// Sets the modification time of `path` under the location to `seconds` after [`NOON`].
    pub fn touch(&self, path: &str, seconds: u64) {
        self.touch_path(&self.location().join(path), seconds);
    }

    fn touch_path(&self, path: &Path, seconds: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(NOON + seconds);
        file.set_modified(at).unwrap();
    }

    /// Runs `sql` in a DuckDB connection without limits, to write fixtures DuckDB alone
    /// writes, such as Parquet and compressed files.
    pub fn duckdb(&self, sql: &str) {
        let mut connection = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        for statement in sql
            .split(';')
            .filter(|statement| !statement.trim().is_empty())
        {
            connection.execute(statement, &[]).unwrap();
        }
    }

    /// Loads `table` of `source` through `fs`, in a process that crashes after `crash`
    /// commits, raw and ops together; `None` never crashes.
    pub fn load_with(
        &mut self,
        fs: &dyn FileSystem,
        source: &Source,
        crash: Option<usize>,
    ) -> Result<FileOutcome, FileLoadError> {
        self.load_projected(fs, source, crash, None)
    }

    /// [`World::load_with`], reading only the columns of `projection` when given.
    pub fn load_projected(
        &mut self,
        fs: &dyn FileSystem,
        source: &Source,
        crash: Option<usize>,
        projection: Option<&[String]>,
    ) -> Result<FileOutcome, FileLoadError> {
        let table = declared(source);
        let left = crash.map(|left| Arc::new(AtomicUsize::new(left)));
        self.raw.crash = left.clone();
        self.ops.crash = left;
        let directory = self.location();
        let load = FileLoad {
            source,
            table: &table,
            location: LOCATION,
            directory: &directory,
            projection,
            raw_version: version(self.raw.commits()),
            ops_version: version(self.ops.commits()),
        };
        let mut stores = Stores {
            raw: &mut self.raw,
            ops: &mut self.ops,
            clock: &self.clock,
            random: &self.random,
            cancel: None,
        };
        let ports = FilePorts {
            fs,
            database: &self.database,
        };
        let outcome = load_files(&mut stores, ports, &load);
        self.raw.crash = None;
        self.ops.crash = None;
        self.clock.advance(Duration::from_secs(60));
        outcome
    }

    /// Loads `table` of `source` through the real file system.
    pub fn load(&mut self, source: &Source) -> Result<FileOutcome, FileLoadError> {
        self.load_with(&RealFileSystem, source, None)
    }

    /// The current table of `orders`.
    pub fn current(&self) -> RecordBatch {
        self.raw.latest("exports__orders")
    }

    /// Every row of `__changes` of `orders`.
    pub fn changes(&self) -> RecordBatch {
        self.raw.latest("exports__orders__changes")
    }

    /// Every row of `ops.load_files`.
    pub fn load_files(&self) -> RecordBatch {
        self.ops.latest("load_files")
    }

    /// Every row of `ops.loads`.
    pub fn loads(&self) -> RecordBatch {
        self.ops.latest("loads")
    }
}

/// The source `exports` of `kind = "files"` declaring `orders` with `table`.
pub fn source(table: Value) -> Source {
    let value = json!({ "kind": "files", "location": LOCATION, "tables": { "orders": table } });
    Source {
        name: "exports".to_owned(),
        file: ConfigFile {
            path: "sources/exports.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

/// The declared table `orders` of `source`.
pub fn declared(source: &Source) -> DeclaredTable {
    mergus_source::declared_tables(source).remove(0)
}

/// The version after `commits` commits.
fn version(commits: usize) -> Option<VersionRef> {
    (commits > 0).then(|| VersionRef::new(commits.to_string()))
}

/// The values of column `name` of `batch` as text, NULL as `None`.
pub fn column(batch: &RecordBatch, name: &str) -> Vec<Option<String>> {
    let column = batch
        .column_by_name(name)
        .unwrap_or_else(|| panic!("no column `{name}`"));
    let column = cast(column, &DataType::Utf8).unwrap();
    let column = column.as_string::<i32>();
    (0..column.len())
        .map(|index| (!column.is_null(index)).then(|| column.value(index).to_owned()))
        .collect()
}

/// The values of column `name` of `batch` as text, NULL as `"NULL"`, sorted.
pub fn sorted(batch: &RecordBatch, name: &str) -> Vec<String> {
    let mut values: Vec<String> = column(batch, name)
        .into_iter()
        .map(|value| value.unwrap_or_else(|| "NULL".to_owned()))
        .collect();
    values.sort();
    values
}

/// The rows of `ops.load_files` of the load `load_id`, as `path status rows`, by path.
pub fn statuses(world: &World, load_id: &str) -> Vec<String> {
    let files = world.load_files();
    let ids = column(&files, "load_id");
    let paths = column(&files, "path");
    let status = column(&files, "status");
    let rows = column(&files, "rows");
    let mut lines: Vec<String> = (0..ids.len())
        .filter(|index| ids[*index].as_deref() == Some(load_id))
        .map(|index| {
            format!(
                "{} {} {}",
                paths[index].clone().unwrap(),
                status[index].clone().unwrap(),
                rows[index].clone().unwrap()
            )
        })
        .collect();
    lines.sort();
    lines
}

/// Makes everything under `path` writable again, so that it can be removed.
pub fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.is_dir() {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        for entry in std::fs::read_dir(path).unwrap() {
            make_writable(&entry.unwrap().path());
        }
    } else if metadata.is_file() {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
}
