//! MG-REQ-0390 on a real store and real files: a loaded table takes another name with its rows and
//! its changes, whole or not at all, wherever the program stops. The tests skip when the DuckDB
//! extensions are not cached and cannot be downloaded and `CI` is unset.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::RecordBatch;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    FileSystem, LoadedExtension, Message, PortError, SqlText, SqlValue, Writer, sql,
};
use mergus_project::{read_configuration, read_layout};
use mergus_sim::WrittenModel;
use mergus_upkeep::{Rename, Renamed, Renaming, RenamingError};

use crate::ending::Ending;
use crate::moving::{database, number, side};

/// A connection that loads `orders`, whose column `email` is personal.
pub(crate) const SOURCE: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"files/shop.duckdb\"\n\n\
                      [tables.orders]\nkey = \"id\"\ndeletes = \"none\"\n\
                      \n[pii]\n\"orders.email\" = { allow = true, reason = \"a test\" }\n";

/// The files of the project, by their paths.
fn written() -> Vec<(String, String)> {
    let columns = ["id: int64", "email: string"];
    let reader = "SELECT id FROM orders";
    let models = [
        WrittenModel::external("raw.orders", &columns).at("code/sources"),
        WrittenModel::sql("gold.sales.ids", &["raw.orders"], &["id: int64"], reader),
    ];
    let mut files: Vec<_> = models.iter().flat_map(WrittenModel::files).collect();
    files.push((
        "code/project.toml".to_owned(),
        "name = \"shop\"\n".to_owned(),
    ));
    files.push(("code/sources/shop.toml".to_owned(), SOURCE.to_owned()));
    files
}

/// Each statement that writes what the tables of the store have.
fn statements() -> [SqlText; 8] {
    [
        sql!("CREATE SCHEMA mergus_store.raw"),
        sql!("CREATE TABLE mergus_store.raw.orders (id BIGINT, email VARCHAR)"),
        sql!("INSERT INTO mergus_store.raw.orders SELECT i, i || '@a.b' FROM range(50) AS r(i)"),
        sql!("DELETE FROM mergus_store.raw.orders WHERE id < 10"),
        sql!("INSERT INTO mergus_store.raw.orders VALUES (NULL, NULL), (NULL, NULL)"),
        sql!(
            "CREATE TABLE mergus_store.raw.orders__changes (id BIGINT, email VARCHAR, op VARCHAR)"
        ),
        sql!(
            "INSERT INTO mergus_store.raw.orders__changes SELECT i, 'x', 'i' FROM range(60) AS r(i)"
        ),
        sql!("CREATE TABLE mergus_store.raw.lines AS SELECT 1 AS id"),
    ]
}

/// A project in a new folder, whose store has `raw.orders` and its changes.
pub(crate) fn project(database: &dyn Database, name: &str) -> PathBuf {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("renaming-{name}"));
    for (path, text) in written() {
        let path = root.join(path);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }
    for folder in ["old", "data"] {
        RealFileSystem.create_dir_all(&root.join(folder)).unwrap();
    }
    let mut session = opened(database, &root);
    for statement in statements() {
        session.execute(&statement, &[]).unwrap();
    }
    root
}

fn opened(database: &dyn Database, root: &Path) -> Box<dyn DatabaseConnection> {
    let mut session = database.connect_own().unwrap();
    let store = side(root, "old").store;
    session
        .attach_ducklake(&store.catalog, &DuckLakeAccess::default())
        .unwrap();
    session
}

/// What changes in the files of `root` when `from` is called `to`.
pub(crate) fn plan(root: &Path, from: &str, to: &str) -> Rename {
    let files = &RealFileSystem;
    let layout = read_layout(files, root).unwrap();
    let configuration = read_configuration(files, root).unwrap();
    let renamed = Renamed {
        files,
        root,
        layout: &layout,
        configuration: &configuration,
    };
    renamed.plan(from, to).unwrap()
}

/// The loaded tables of the store of `root`, each with how many rows it has and what they say.
pub(crate) fn loaded(database: &dyn Database, root: &Path) -> Vec<(String, i64)> {
    let mut session = opened(database, root);
    let names = sql!(
        "SELECT table_name FROM duckdb_tables() \
         WHERE database_name = 'mergus_store' AND schema_name = 'raw' ORDER BY ALL"
    );
    let batches = session.query_arrow(&names, &[]).unwrap();
    let mut names = Vec::new();
    for batch in &batches {
        let column = arrow::array::AsArray::as_string::<i32>(batch.column(0)).clone();
        names.extend(column.iter().flatten().map(str::to_owned));
    }
    names
        .into_iter()
        .map(|name| {
            let of = mergus_ports::quote_qualified(&["mergus_store", "raw", &name]);
            let sum = sql!(
                "SELECT (sum(hash(t)::HUGEINT) % 1000000007)::BIGINT FROM {of} AS t",
                of
            );
            let sum = number(session.as_mut(), &sum);
            (name, sum)
        })
        .collect()
}

/// The files of the code of `root`, with their texts, sorted, and those of a rename that has not
/// ended.
fn files(root: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut folders = vec![root.join("code"), root.join("mergus/operations")];
    while let Some(folder) = folders.pop() {
        for path in RealFileSystem.list_dir(&folder).unwrap_or_default() {
            if RealFileSystem.list_dir(&path).is_ok() {
                folders.push(path);
                continue;
            }
            let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
            let shown = path.strip_prefix(root).unwrap().display().to_string();
            // What a write that stopped leaves is no file of the project.
            if !shown.ends_with(".new") {
                found.push((shown.replace('\\', "/"), text));
            }
        }
    }
    found.sort();
    found
}

/// Both the store and the files of `root`.
type State = (Vec<(String, i64)>, Vec<(String, String)>);

pub(crate) fn state(database: &dyn Database, root: &Path) -> State {
    (loaded(database, root), files(root))
}

/// The rename of `raw.orders` to `to` with `files` and `store`.
pub(crate) fn renamed(
    (files, store): (&dyn FileSystem, &dyn Database),
    root: &Path,
    (to, rename): (&str, &Rename),
) -> Result<(), RenamingError> {
    let catalog = side(root, "old").store;
    let renaming = Renaming {
        files,
        root,
        store: Some((store, &catalog)),
    };
    renaming.apply(("raw.orders", to), rename, true)
}

/// Ends what a rename left, as the next command does.
fn settled(database: &dyn Database, root: &Path) -> bool {
    let catalog = side(root, "old").store;
    let renaming = Renaming {
        files: &RealFileSystem,
        root,
        store: Some((database, &catalog)),
    };
    renaming.settle().unwrap()
}

/// The files and the store of a program that ends after a number of steps.
type Stop<'a> = dyn Fn(usize) -> (Box<dyn FileSystem>, Box<dyn Database>) + Sync + 'a;

/// Stops the rename to `to` after each of its steps, with `stop`, until one ends. Each time, the
/// next command finds the whole project with one name, the former or the new, and says so.
fn cut(database: &RealDatabase, (name, to): (&str, &str), stop: &Stop<'_>) -> [usize; 2] {
    let whole = project(database, &format!("{name}-whole"));
    let before = state(database, &whole);
    let rename = plan(&whole, "raw.orders", to);
    renamed((&RealFileSystem, database), &whole, (to, &rename)).unwrap();
    let after = state(database, &whole);
    assert_ne!(before, after);
    assert!(!settled(database, &whole), "nothing is left");

    let mut ends = [0, 0];
    for step in 0.. {
        let root = project(database, &format!("{name}-{step}"));
        let (files, store) = stop(step);
        let done = renamed((files.as_ref(), store.as_ref()), &root, (to, &rename));
        drop(store);
        settled(database, &root);
        let found = state(database, &root);
        assert!(found == before || found == after, "{step}: {found:?}");
        ends[usize::from(found == after)] += 1;
        assert!(!settled(database, &root), "{step}: it is ended once");
        if done.is_ok() {
            assert_eq!(found, after);
            return ends;
        }
        // The same command again gives the table its name.
        if found == before {
            renamed((&RealFileSystem, database), &root, (to, &rename)).unwrap();
            assert_eq!(state(database, &root), after, "{step}");
        }
    }
    panic!("a rename has no end")
}

/// The database `inner` for a program that ends after some statements: it runs nothing more.
struct Stopping {
    inner: RealDatabase,
    left: Arc<AtomicUsize>,
}

struct Stopped {
    inner: Box<dyn DatabaseConnection>,
    left: Arc<AtomicUsize>,
}

impl Stopped {
    fn step(&self) -> Result<(), PortError> {
        let less = |left: usize| left.checked_sub(1);
        self.left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, less)
            .map(|_| ())
            .map_err(|_| PortError::Failed(Message::said("the program ended")))
    }
}

impl Database for Stopping {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let left = Arc::clone(&self.left);
        let inner = self.inner.connect(location)?;
        Ok(Box::new(Stopped { inner, left }))
    }
}

impl DatabaseConnection for Stopped {
    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.step()?;
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.step()?;
        self.inner.query_arrow(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.step()?;
        self.inner.attach_ducklake(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}

/// MG-REQ-0390.1: the rows, their changes and the files have one name, wherever the program stops.
#[test]
fn mg_req_0390_loaded_table_renamed_whole_or_not_at_all() {
    let Some(database) = database() else { return };
    let files = |step| -> (Box<dyn FileSystem>, Box<dyn Database>) {
        (Box::new(Ending::after(step)), Box::new(database.clone()))
    };
    let store = |step| -> (Box<dyn FileSystem>, Box<dyn Database>) {
        let left = Arc::new(AtomicUsize::new(step));
        let inner = database.clone();
        (Box::new(RealFileSystem), Box::new(Stopping { inner, left }))
    };
    let (files, store): (&Stop<'_>, &Stop<'_>) = (&files, &store);
    std::thread::scope(|scope| {
        for (name, to) in [("other", "raw.Año_2"), ("case", "raw.Orders")] {
            for (what, stop, least) in [("files", files, [2, 2]), ("store", store, [10, 1])] {
                let database = &database;
                scope.spawn(move || {
                    let name = format!("{name}-{what}");
                    let ends = cut(database, (&name, to), stop);
                    assert!(
                        ends[0] >= least[0] && ends[1] >= least[1],
                        "{name}: {ends:?}"
                    );
                });
            }
        }
    });
}

/// MG-REQ-0552.1: the version of a rename says who asked for it and what it did.
#[test]
fn mg_req_0552_1_the_version_of_a_rename_is_signed() {
    let Some(database) = database() else { return };
    let root = project(&database, "signed");
    let rename = plan(&root, "raw.orders", "raw.bills");
    let mut catalog = side(&root, "old").store;
    catalog.catalog.writer = Some(Writer {
        who: "ana".to_owned(),
        run_id: "r1".to_owned(),
    });
    let renaming = Renaming {
        files: &RealFileSystem,
        root: &root,
        store: Some((&database, &catalog)),
    };
    renaming
        .apply(("raw.orders", "raw.bills"), &rename, true)
        .unwrap();
    let mut session = opened(&database, &root);
    let signed = sql!(
        "SELECT count(*) FROM (SELECT * FROM ducklake_snapshots('mergus_store') \
         ORDER BY snapshot_id DESC LIMIT 1) \
         WHERE author = 'ana' AND commit_message = 'rename of raw.orders to raw.bills' \
         AND commit_extra_info LIKE '%r1%'"
    );
    assert_eq!(number(session.as_mut(), &signed), 1);
}
