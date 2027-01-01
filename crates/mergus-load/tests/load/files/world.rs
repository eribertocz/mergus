//! A project folder on disk, its file source, and the store of one world in memory.

#![cfg(test)]

use std::path::PathBuf;
use std::time::Duration;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_adapter::VersionRef;
use mergus_load::{FileLoad, FileLoadError, FileOutcome, FilePorts, LOADS, Stores, load_files};
use mergus_ports::real::{RealClock, RealDatabase, RealFileSystem};
use mergus_ports::{
    CancelToken, Clock, Database, DatabaseLocation, FileSystem, SqlText, SqlValue, Timestamp,
};
use mergus_project::{ConfigFile, Source};
use mergus_security::PiiKey;
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::DeclaredTable;
use serde_json::{Value, json};

use crate::files::memory::Memory;
use crate::work::{Dies, Work};

/// 2026-01-01T12:00:00Z, in seconds since the epoch: the start of the simulated clock.
pub const NOON: u64 = 1_767_268_800;

/// The location of the source, relative to the project root.
pub const LOCATION: &str = "data";

/// A project folder holding the files of the source `exports`, and the store of one world.
pub struct World {
    pub root: PathBuf,
    pub store: Memory,
    pub work: Work,
    pub clock: SimClock,
    pub random: SimRandom,
    pub database: RealDatabase,
    /// The key of the pseudonyms of the loads; `None` resolves none.
    pub pii_key: Option<PiiKey>,
    /// Whether its loads are cancelled before they read a file.
    pub is_cancelled: bool,
}

#[cfg(test)]
impl World {
    /// A world whose project folder is new, under the target directory of the tests, and
    /// empty but for its location.
    pub fn new(name: &str) -> Self {
        let root =
            crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("mergus-files-{name}"));
        RealFileSystem.create_dir_all(&root.join(LOCATION)).unwrap();
        Self {
            database: RealDatabase::new(&root.join("cache")),
            root,
            store: Memory::default(),
            work: Work::default(),
            clock: SimClock::new(
                1,
                Timestamp::from_unix_nanos(i128::from(NOON) * 1_000_000_000),
                ClockFaults::default(),
            ),
            random: SimRandom::new(7),
            pii_key: None,
            is_cancelled: false,
        }
    }

    /// The directory the location names.
    pub fn location(&self) -> PathBuf {
        self.root.join(LOCATION)
    }

    /// Writes `contents` to `path` under the location.
    pub fn write(&self, path: &str, contents: &[u8]) {
        let path = self.location().join(path);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, contents).unwrap();
    }

    /// Writes the same bytes to `path` under the location in a later second, so that only
    /// its modification time changes.
    pub fn touch(&self, path: &str) {
        let bytes = RealFileSystem.read(&self.location().join(path)).unwrap();
        RealClock::new().sleep(Duration::from_millis(1_100));
        self.write(path, &bytes);
    }

    /// The modification time of `path` under the location, in whole seconds.
    pub fn modified(&self, path: &str) -> i64 {
        let entry = RealFileSystem.entry(&self.location().join(path)).unwrap();
        i64::try_from(entry.modified.unix_nanos().div_euclid(1_000_000_000)).unwrap()
    }

    /// Runs each statement in one DuckDB connection without limits, with the path of its file
    /// under the location bound to its `?`, to write fixtures DuckDB alone writes, such as
    /// Parquet and compressed files.
    pub fn duckdb(&self, statements: &[(&str, Option<&str>)]) {
        let mut connection = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        for (sql, file) in statements {
            let params: Vec<SqlValue> = file
                .iter()
                .map(|file| {
                    SqlValue::Text(self.location().join(file).to_string_lossy().into_owned())
                })
                .collect();
            connection
                .execute(&SqlText::external(*sql), &params)
                .unwrap();
        }
    }

    /// Loads `table` of `source` through `fs`, in a process that crashes after `crash`
    /// files are kept; `None` never crashes.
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
        self.store.crash = self.work.start(crash.map(Dies::AfterParts));
        let directory = self.location();
        let load = FileLoad {
            source,
            table: &table,
            location: LOCATION,
            directory: &directory,
            projection,
            version: version(self.store.commits()),
            pii_key: self.pii_key.as_ref(),
        };
        let cancel = CancelToken::new();
        if self.is_cancelled {
            cancel.cancel();
        }
        let mut stores = Stores {
            store: &mut self.store,
            clock: &self.clock,
            random: &self.random,
            cancel: Some(&cancel),
            witness: None,
            parts: self.work.parts(),
        };
        let ports = FilePorts {
            fs,
            database: &self.database,
        };
        let outcome = load_files(&mut stores, ports, &load);
        self.store.crash = None;
        self.clock.advance(Duration::from_secs(60));
        outcome
    }

    /// Loads `table` of `source` through the real file system.
    pub fn load(&mut self, source: &Source) -> Result<FileOutcome, FileLoadError> {
        self.load_with(&RealFileSystem, source, None)
    }

    /// The current table of `orders`.
    pub fn current(&self) -> RecordBatch {
        self.store.latest("raw.orders")
    }

    /// Every row of `__changes` of `orders`.
    pub fn changes(&self) -> RecordBatch {
        self.store.latest("raw.orders__changes")
    }

    /// Every row of `mergus.load_files`.
    pub fn load_files(&self) -> RecordBatch {
        self.store.latest("mergus.load_files")
    }

    /// Every row of `mergus.loads`.
    pub fn loads(&self) -> RecordBatch {
        self.store.latest(LOADS)
    }
}

/// The source `exports` of `kind = "files"` declaring `orders` with `table`.
pub fn source(table: Value) -> Source {
    let value = json!({ "kind": "files", "location": LOCATION, "tables": { "orders": table } });
    Source {
        name: "exports".to_owned(),
        file: ConfigFile {
            path: "code/sources/exports.toml".to_owned(),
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

/// The rows of `mergus.load_files` of the load `load_id`, as `path status rows`, by path.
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
