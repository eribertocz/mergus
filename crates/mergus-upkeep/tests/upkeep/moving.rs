//! MG-REQ-0535 on real files: the catalog and operations of a project go to another place without
//! moving a data file, and a move stopped at any step begins again. Both sides are in SQLite, which
//! needs no server; `containers` of `mergus-cli` moves them to a real PostgreSQL and back. The tests
//! skip when the DuckDB extensions are not cached and cannot be downloaded and `CI` is unset.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread;

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_adapter_ducklake::SqlCatalog;
use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Environment,
    Extension, FileSystem, PortError, SqlText, SqlValue, sql,
};
use mergus_project::{Configuration, read_configuration};
use mergus_upkeep::{MoveError, Moving, ProjectMove, Side, hold_writers, set_catalog, used};

use crate::ending::Ending;

/// The database, or `None` where its extensions cannot be had.
pub(crate) fn database() -> Option<RealDatabase> {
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
pub(crate) fn side(root: &Path, name: &str) -> Side {
    let store = SqlCatalog {
        catalog: DuckLakeCatalog {
            alias: "mergus_store".to_owned(),
            metadata: format!(
                "sqlite:{}",
                root.join(name).join("catalog.sqlite").display()
            ),
            data_path: format!("{}/", root.join("data").display()),
            encrypted: false,
            writer: None,
        },
        name: name.to_owned(),
        snapshot: None,
    };
    let place = OpsPlace::Sqlite(root.join(name).join("operations.sqlite"));
    Side::new(store, OpsSettings::new(place, root.join("work"), None))
}

/// A session with the store of `side`.
fn opened(database: &dyn Database, side: &Side) -> Box<dyn DatabaseConnection> {
    let mut session = database.connect_own().unwrap();
    session
        .attach_ducklake(&side.store.catalog, &DuckLakeAccess::default())
        .unwrap();
    session
}

/// The number that `query` gives.
pub(crate) fn number(session: &mut dyn DatabaseConnection, query: &SqlText) -> i64 {
    let rows = session.query_arrow(query, &[]).unwrap();
    rows[0].column(0).as_primitive::<Int64Type>().value(0)
}

/// Every row that a reader finds: those of today, those of an earlier version, and the versions.
pub(crate) fn content(database: &dyn Database, side: &Side) -> [i64; 4] {
    let mut session = opened(database, side);
    [
        sql!("SELECT sum(id)::BIGINT FROM mergus_store.raw.sales"),
        sql!("SELECT sum(id)::BIGINT FROM mergus_store.raw.sales AT (VERSION => 2)"),
        sql!("SELECT count(*) FROM mergus_store.gold.few WHERE name = 'one' AND paid"),
        sql!("SELECT max(snapshot_id)::BIGINT FROM ducklake_snapshots('mergus_store')"),
    ]
    .map(|query| number(session.as_mut(), &query))
}

/// A project in a new folder whose catalog is `old/catalog.sqlite`: a table in data files, with rows
/// deleted and updated, one whose rows DuckLake keeps in the catalog, and operations.
pub(crate) fn project(database: &dyn Database, name: &str) -> PathBuf {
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

pub(crate) const OLD: &str = "name = \"shop\" # old\n";
const NEW: &str = "name = \"shop\" # new\n";

/// The data files of `root`, with their bytes.
pub(crate) fn data(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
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
pub(crate) fn names(root: &Path, name: &str) -> Vec<String> {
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

/// The configuration of the project at `root`, and the one it has once its catalog moved.
fn both(root: &Path) -> [Configuration; 2] {
    let old = read_configuration(&RealFileSystem, root).unwrap();
    let mut new = old.clone();
    set_catalog(&mut new, Some("{ secret = \"lake\" }"));
    [old, new]
}

/// The project at `root` between the two of `configurations`.
fn between<'a>(
    files: &'a dyn FileSystem,
    root: &'a Path,
    [from, to]: &'a [Configuration; 2],
) -> ProjectMove<'a> {
    ProjectMove {
        files,
        root,
        from,
        to,
        text: NEW,
    }
}

/// What `mergus catalog move` does with `moving`, once a person confirmed.
fn moved(
    moving: &Moving<'_>,
    (root, configurations): (&Path, &[Configuration; 2]),
) -> Result<Vec<String>, String> {
    let project = between(moving.files, root, configurations);
    moving.copy().map_err(|error| error.to_string())?;
    project.write().map_err(|error| error.to_string())?;
    match project.retire(moving) {
        (kept, None) => Ok(kept),
        (_, Some(warning)) => Err(warning.message.to_string()),
    }
}

/// The former catalog and operations, once retired.
pub(crate) const FORMER: [&str; 2] = [
    "catalog.before-postgresql.sqlite",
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
    assert_eq!(names(&root, "old"), ["catalog.sqlite", "operations.sqlite"]);

    let kept = moved(&moving, (&root, &both(&root))).unwrap();
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(names(&root, "old"), FORMER);
    assert_eq!(names(&root, "new"), ["catalog.sqlite", "operations.sqlite"]);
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
    let file = root.join("new/catalog.sqlite").display().to_string();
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

/// Ends the move `again`, which was stopped before `project.toml` named the new catalog, or after it
/// when `is_new`: then it is in use, and what the project writes there is no copy that a move may
/// begin again.
fn ended(
    again: &Moving<'_>,
    (root, configurations): (&Path, &[Configuration; 2]),
    is_new: bool,
) -> Result<(), String> {
    let in_use = &configurations[usize::from(is_new)];
    let side = || Ok::<_, MoveError>(again.to.clone());
    let ports = (again.files, Some(again.database));
    used(ports, root, in_use, side).map_err(|error| error.to_string())?;
    if !is_new {
        return moved(again, (root, configurations)).map(|_| ());
    }
    match again.check() {
        Err(MoveError::NotEmpty { .. }) => {}
        other => return Err(format!("the catalog in use can be written over: {other:?}")),
    }
    let (_, warning) = between(again.files, root, configurations).retire(again);
    warning.map_or(Ok(()), |warning| Err(warning.message.to_string()))
}

/// MG-REQ-0535.3: the program that moves the catalog ends at each step of its files in turn, and at
/// each the catalog that `project.toml` names is whole, and the same command ends the move.
#[test]
fn mg_req_0535_3_a_move_stopped_at_any_step_begins_again() {
    let Some(database) = database() else { return };
    let mut named = [0, 0];
    let mut whole = false;
    let database = &database;
    // Several steps at once, each in a project of its own.
    for first in (0..).step_by(AT_ONCE) {
        thread::scope(|scope| {
            let steps = first..first + AT_ONCE;
            let stops: Vec<_> = steps
                .map(|steps| scope.spawn(move || stopped_after(database, steps)))
                .collect();
            for stop in stops {
                let (is_new, ended) = stop.join().unwrap();
                named[usize::from(is_new)] += usize::from(!ended);
                whole |= ended;
            }
        });
        if whole {
            break;
        }
    }
    assert!(named[0] > 5 && named[1] > 2, "{named:?}");
}

/// How many moves are stopped at once.
pub(crate) const AT_ONCE: usize = 4;

/// Stops a move after `steps` changes to its files and begins it again; whether `project.toml`
/// named the new catalog when it stopped, and whether the move ended before.
fn stopped_after(database: &RealDatabase, steps: usize) -> (bool, bool) {
    let clock = RealClock::new();
    let root = project(database, &format!("stopped-{steps}"));
    let configurations = both(&root);
    let ending = Ending::after(steps);
    let whole = content(database, &side(&root, "old"));
    let stopped = moved(
        &moving(database, (&ending, &clock), &root),
        (&root, &configurations),
    );
    let text = RealFileSystem
        .read(&root.join("code/project.toml"))
        .unwrap();
    let is_new = text == NEW.as_bytes();
    assert!(is_new || text == OLD.as_bytes(), "step {steps}: {text:?}");
    let again = moving(database, (&RealFileSystem, &clock), &root);
    if !is_new {
        let old = content(database, &again.from);
        assert_eq!(old[..3], whole[..3], "step {steps}");
    }
    ended(&again, (&root, &configurations), is_new)
        .unwrap_or_else(|error| panic!("step {steps}: {error}"));
    assert_eq!(
        content(database, &again.to)[..3],
        whole[..3],
        "step {steps}"
    );
    assert_eq!(names(&root, "old"), FORMER, "step {steps}");
    assert_eq!(
        names(&root, "new"),
        ["catalog.sqlite", "operations.sqlite"],
        "step {steps}"
    );
    (is_new, stopped.is_ok())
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
