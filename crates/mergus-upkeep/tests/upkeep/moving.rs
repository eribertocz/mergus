//! MG-REQ-0535 on real files: the catalog and operations of a project go to another place without
//! moving a data file, and a move stopped at any step begins again. Both sides are in SQLite, which
//! needs no server; `containers` of `mergus-cli` moves them to a real PostgreSQL and back. The tests
//! skip when the DuckDB extensions are not cached and cannot be downloaded and `CI` is unset.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_adapter_ducklake::SqlCatalog;
use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Entry,
    Environment, Extension, FileLock, FileSystem, Message, PortError, SeekRead, SqlText, SqlValue,
    sql,
};
use mergus_project::{Configuration, read_configuration};
use mergus_upkeep::{MoveError, Moving, ProjectMove, Side, hold_writers};

/// The database, or `None` where its extensions cannot be had.
fn database() -> Option<RealDatabase> {
    let ci = RealEnvironment.var("CI").is_some();
    let database = RealDatabase::new(&RealEnvironment.cache_dir()?);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for extension in [Extension::DuckLake, Extension::Sqlite] {
        match session.load_extension(extension) {
            Ok(()) => {}
            Err(PortError::ExtensionUnavailable { .. }) if !ci => return None,
            Err(error) => panic!("the DuckDB extension `{}`: {error}", extension.name()),
        }
    }
    Some(database)
}

/// The store in the folder `name` of `root`, whose data is always in `data/`, with its operations.
fn side(root: &Path, name: &str) -> Side {
    let store = SqlCatalog {
        catalog: DuckLakeCatalog {
            alias: "mergus_store".to_owned(),
            metadata: format!("sqlite:{}", root.join(name).join("lake.sqlite").display()),
            data_path: format!("{}/", root.join("data").display()),
            encrypted: false,
        },
        name: name.to_owned(),
    };
    let place = OpsPlace::Sqlite(root.join(name).join("operations.sqlite"));
    Side::new(store, OpsSettings::new(place, root.join("work"), None))
}

/// A session with the store of `side`.
fn opened(database: &dyn Database, side: &Side) -> Box<dyn DatabaseConnection> {
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    session
        .attach_ducklake(&side.store.catalog, &DuckLakeAccess::default())
        .unwrap();
    session
}

/// The number that `query` gives.
fn number(session: &mut dyn DatabaseConnection, query: &SqlText) -> i64 {
    let rows = session.query_arrow(query, &[]).unwrap();
    rows[0].column(0).as_primitive::<Int64Type>().value(0)
}

/// Every row that a reader finds: those of today, those of an earlier version, and the versions.
fn content(database: &dyn Database, side: &Side) -> [i64; 4] {
    let mut session = opened(database, side);
    [
        sql!("SELECT sum(id)::BIGINT FROM mergus_store.raw.sales"),
        sql!("SELECT sum(id)::BIGINT FROM mergus_store.raw.sales AT (VERSION => 2)"),
        sql!("SELECT count(*) FROM mergus_store.gold.few WHERE name = 'one' AND paid"),
        sql!("SELECT max(snapshot_id)::BIGINT FROM ducklake_snapshots('mergus_store')"),
    ]
    .map(|query| number(session.as_mut(), &query))
}

/// A project in a new folder whose catalog is `old/lake.sqlite`: a table in data files, with rows
/// deleted and updated, one whose rows DuckLake keeps in the catalog, and operations.
fn project(database: &dyn Database, name: &str) -> PathBuf {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("moving-{name}"));
    for folder in ["code", "old", "data"] {
        RealFileSystem.create_dir_all(&root.join(folder)).unwrap();
    }
    let toml = root.join("code/project.toml");
    RealFileSystem.write(&toml, OLD.as_bytes()).unwrap();
    let old = side(&root, "old");
    let mut session = opened(database, &old);
    for statement in [
        sql!("CREATE SCHEMA mergus_store.raw"),
        sql!("CREATE TABLE mergus_store.raw.sales AS SELECT range AS id FROM range(5000)"),
        sql!("DELETE FROM mergus_store.raw.sales WHERE id < 10"),
        sql!("UPDATE mergus_store.raw.sales SET id = 7 WHERE id = 4000"),
        sql!("CREATE SCHEMA mergus_store.gold"),
        sql!("CREATE TABLE mergus_store.gold.few (name VARCHAR, day DATE, paid BOOLEAN)"),
        sql!(
            "INSERT INTO mergus_store.gold.few VALUES ('one', '2026-01-02', true), (NULL, NULL, false)"
        ),
    ] {
        session.execute(&statement, &[]).unwrap();
    }
    drop(session);
    let clock = RealClock::new();
    let mut operations =
        OpsStore::open(database, &RealFileSystem, &old.operations, &clock).unwrap();
    let journal = operations.table(&mergus_ops::tables::JOURNAL);
    let row = sql!(
        "INSERT INTO {journal} SELECT 'r' || range, range, '{{}}' FROM range(3)",
        journal
    );
    operations.execute(&row, &[]).unwrap();
    root
}

const OLD: &str = "name = \"shop\" # old\n";
const NEW: &str = "name = \"shop\" # new\n";

/// The data files of `root`, with their bytes.
fn data(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.join("data")];
    while let Some(folder) = folders.pop() {
        for path in RealFileSystem.list_dir(&folder).unwrap() {
            match RealFileSystem.list_dir(&path) {
                Ok(_) => folders.push(path),
                Err(_) => {
                    let bytes = RealFileSystem.read(&path).unwrap();
                    found.insert(path, bytes);
                }
            }
        }
    }
    found
}

/// The names in the folder `name` of `root`, sorted, without what SQLite leaves beside a file.
fn names(root: &Path, name: &str) -> Vec<String> {
    let paths = RealFileSystem
        .list_dir(&root.join(name))
        .unwrap_or_default();
    let names = paths
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned());
    let mut names: Vec<_> = names
        .filter(|name| !name.ends_with("-wal") && !name.ends_with("-shm"))
        .collect();
    names.sort();
    names
}

/// The move of `root` from `old` to `new`.
fn moving<'a>(
    database: &'a dyn Database,
    (files, clock): (&'a dyn FileSystem, &'a RealClock),
    root: &Path,
) -> Moving<'a> {
    Moving {
        database,
        files,
        clock,
        from: side(root, "old"),
        to: side(root, "new"),
        mark: "a copy".to_owned(),
    }
}

/// What `mergus catalog move` does with `moving`, once a person confirmed.
fn moved(
    moving: &Moving<'_>,
    (root, configuration): (&Path, &Configuration),
) -> Result<Vec<String>, String> {
    let project = ProjectMove {
        files: moving.files,
        root,
        from: configuration,
        to: configuration,
        text: NEW,
    };
    moving.copy().map_err(|error| error.to_string())?;
    project.write().map_err(|error| error.to_string())?;
    moving.retire().map_err(|error| error.to_string())
}

/// The former catalog and operations, once retired.
const FORMER: [&str; 2] = [
    "lake.before-postgresql.sqlite",
    "operations.before-postgresql.sqlite",
];

/// MG-REQ-0535.1, .2, .4 to .6: what is copied is said and nothing is written before; then every
/// table, version and row is in the new catalog, over the same data files, and the former ones stay
/// under another name.
#[test]
fn mg_req_0535_catalogs_moved_without_moving_data() {
    let Some(database) = database() else { return };
    let root = project(&database, "whole");
    let clock = RealClock::new();
    let moving = moving(&database, (&RealFileSystem, &clock), &root);
    let before = (content(&database, &moving.from), data(&root));
    let copied = moving.check().unwrap();
    assert_eq!((copied.tables, copied.versions), (2, before.0[3] + 1));
    assert_eq!(copied.operations, 3);
    assert_eq!(names(&root, "new"), [""; 0]);
    assert_eq!(names(&root, "old"), ["lake.sqlite", "operations.sqlite"]);

    let configuration = read_configuration(&RealFileSystem, &root).unwrap();
    let kept = moved(&moving, (&root, &configuration)).unwrap();
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(names(&root, "old"), FORMER);
    assert_eq!(names(&root, "new"), ["lake.sqlite", "operations.sqlite"]);
    // Writing the rows that the catalog kept is a version of its own (MG-REQ-0535.4).
    let after = content(&database, &moving.to);
    assert_eq!(after[..3], before.0[..3]);
    assert!(after[3] >= before.0[3], "{after:?}");
    let files = data(&root);
    assert!(
        before
            .1
            .iter()
            .all(|(path, bytes)| files.get(path) == Some(bytes))
    );
    let mut session = database
        .connect(&DatabaseLocation::File(root.join("in-the-catalog.duckdb")))
        .unwrap();
    session.load_extension(Extension::Sqlite).unwrap();
    let file = root.join("new/lake.sqlite").display().to_string();
    let attach = sql!("ATTACH ? AS lake (TYPE sqlite, READ_ONLY)");
    session.execute(&attach, &[SqlValue::Text(file)]).unwrap();
    let kept = sql!("SELECT coalesce(sum(record_count), 0)::BIGINT FROM lake.ducklake_data_file");
    assert!(number(session.as_mut(), &kept) >= 5002);

    // The new place holds a store now: no move begins over it.
    let error = moving.check().unwrap_err();
    assert!(matches!(error, MoveError::NotEmpty { .. }), "{error}");
    assert_eq!(error.code(), "MG-0516");
    let error = moving.copy().unwrap_err();
    assert!(
        matches!(error, MoveError::Failed { .. } | MoveError::NotEmpty { .. }),
        "{error}"
    );
    assert_eq!(content(&database, &moving.to), after);
}

/// MG-REQ-0535.3: the program that moves the catalog ends at each step of its files in turn, and at
/// each the catalog that `project.toml` names is whole, and the same command ends the move.
#[test]
fn mg_req_0535_3_a_move_stopped_at_any_step_begins_again() {
    let Some(database) = database() else { return };
    let clock = RealClock::new();
    let mut named = [0, 0];
    for steps in 0.. {
        let root = project(&database, &format!("stopped-{steps}"));
        let configuration = read_configuration(&RealFileSystem, &root).unwrap();
        let ending = Ending::after(steps);
        let whole = content(&database, &side(&root, "old"));
        let stopped = moved(
            &moving(&database, (&ending, &clock), &root),
            (&root, &configuration),
        );
        let text = RealFileSystem
            .read(&root.join("code/project.toml"))
            .unwrap();
        let is_new = text == NEW.as_bytes();
        assert!(is_new || text == OLD.as_bytes(), "step {steps}: {text:?}");
        named[usize::from(is_new)] += 1;
        let again = moving(&database, (&RealFileSystem, &clock), &root);
        if is_new {
            again
                .retire()
                .unwrap_or_else(|error| panic!("step {steps}: {error}"));
        } else {
            assert_eq!(
                content(&database, &again.from)[..3],
                whole[..3],
                "step {steps}"
            );
            moved(&again, (&root, &configuration))
                .unwrap_or_else(|error| panic!("step {steps}: {error}"));
        }
        assert_eq!(
            content(&database, &again.to)[..3],
            whole[..3],
            "step {steps}"
        );
        assert_eq!(names(&root, "old"), FORMER, "step {steps}");
        assert_eq!(
            names(&root, "new"),
            ["lake.sqlite", "operations.sqlite"],
            "step {steps}"
        );
        if stopped.is_ok() {
            break;
        }
    }
    assert!(named[0] > 5 && named[1] > 2, "{named:?}");
}

/// MG-REQ-0535.1: while one command moves the catalog no other one does.
#[test]
fn mg_req_0535_1_one_move_at_a_time() {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "moving-held");
    let held = hold_writers(&RealFileSystem, &root).unwrap();
    assert!(held.is_some());
    assert!(hold_writers(&RealFileSystem, &root).unwrap().is_none());
    drop(held);
    assert!(hold_writers(&RealFileSystem, &root).unwrap().is_some());
}

/// The files of this computer for a program that ends after some changes: it changes nothing more.
struct Ending {
    left: AtomicUsize,
}

impl Ending {
    fn after(steps: usize) -> Self {
        Self {
            left: AtomicUsize::new(steps),
        }
    }

    /// Whether the program is still there for one change more.
    fn step(&self) -> Result<(), PortError> {
        self.left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .map(|_| ())
            .map_err(|_| PortError::Failed(Message::said("the program ended")))
    }
}

impl FileSystem for Ending {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        RealFileSystem.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        RealFileSystem.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn std::io::Write + Send>, PortError> {
        self.step().and_then(|()| RealFileSystem.create(path))
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.write(path, contents))
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        RealFileSystem.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.step().and_then(|()| RealFileSystem.remove_file(path))
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.remove_dir_all(path))
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.step().and_then(|()| RealFileSystem.rename(from, to))
    }

    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.rename_dir(from, to))
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.step()
            .and_then(|()| RealFileSystem.create_dir_all(path))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        RealFileSystem.entry(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }
}
