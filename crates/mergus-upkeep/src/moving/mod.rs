//! The move of the catalog and of operations between SQLite and PostgreSQL (MG-REQ-0535): both are
//! copied, read back whole and compared, and only then does `project.toml` name the new ones. The
//! data files stay where they are.

mod compare;
mod place;
mod project;
mod query;
mod toml;
mod write;

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_contracts::{Text, Told, displayed, text};
use mergus_load::SqlCatalog;
use mergus_ops::{OpsSettings, OpsStore};
use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, FileLock, FileSystem,
    PortError, SqlValue, message, quote_identifier, sql,
};

pub use place::Side;
use place::{Part, STORE, TABLES_OF};
pub use project::{ProjectMove, former, moved_project, moved_since, remembered, set_catalog};
use toml::with_catalog;

/// The code of a move that cannot be done, or whose copy differs from what it copied.
pub const NOT_MOVED: &str = "MG-0516";

/// The file whose lock is held while the catalog moves, in the work folder.
const LOCK: &str = "moving.lock";

/// How long a command that writes waits for a move, and how often it looks.
const WAITS: u32 = 1200;
const PAUSE: Duration = Duration::from_millis(100);

/// Why a catalog was not moved. The former one is in use.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    /// The new place holds something.
    NotEmpty {
        /// The place.
        place: String,
    },
    /// The user of PostgreSQL may not make the schemas.
    MayNotCreate {
        /// The reference of its secret.
        place: String,
    },
    /// The copy is not the same.
    Differs {
        /// The part, and the table of it.
        what: String,
    },
    /// Another command of the project is running.
    Busy,
    /// A step failed.
    Failed {
        /// What was being done.
        doing: Text,
        /// The failure, without a connection.
        source: Box<PortError>,
    },
}

impl MoveError {
    /// The `MG-####` code of the error, the one of the port when it says what to put right.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Failed { source, .. } => match source.as_ref() {
                PortError::Contended { .. }
                | PortError::UnverifiedTls { .. }
                | PortError::OtherEncryption { .. } => source.code().unwrap_or(NOT_MOVED),
                _ => NOT_MOVED,
            },
            _ => NOT_MOVED,
        }
    }
}

impl Told for MoveError {
    fn text(&self) -> Text {
        match self {
            Self::NotEmpty { place } => text!("upkeep-move-not-empty", place),
            Self::MayNotCreate { place } => text!("upkeep-move-may-not-create", place),
            Self::Differs { what } => text!("upkeep-move-differs", what),
            Self::Busy => text!("upkeep-move-busy"),
            Self::Failed { doing, source } => {
                let error: Text = source.text();
                text!("upkeep-move-failed", doing, error)
            }
        }
    }
}

displayed!(MoveError);

/// `error` met while `doing`.
fn failed(doing: Text) -> impl FnOnce(PortError) -> MoveError {
    move |source| MoveError::Failed {
        doing,
        source: Box::new(source),
    }
}

/// What a move copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    /// The tables of the store.
    pub tables: i64,
    /// Its versions.
    pub versions: i64,
    /// Its data files.
    pub files: i64,
    /// The rows of operations.
    pub operations: i64,
}

/// A move of the catalog and operations of a project from one side to the other.
pub struct Moving<'a> {
    /// The database that reads and writes both kinds.
    pub database: &'a dyn Database,
    /// The files of the project.
    pub files: &'a dyn FileSystem,
    /// The clock of the waits.
    pub clock: &'a dyn Clock,
    /// Where they are.
    pub from: Side,
    /// Where they go.
    pub to: Side,
    /// What names the project and its folder: only a copy that a move of the same one left is
    /// begun again (MG-REQ-0535.3).
    pub mark: String,
}

impl Moving<'_> {
    /// Checks that the new place can be used and is empty, and says what is copied. Nothing is
    /// written (MG-REQ-0535.1).
    ///
    /// # Errors
    ///
    /// Fails when either side cannot be opened, or the new one cannot be used.
    pub fn check(&self) -> Result<Copied, MoveError> {
        self.to.usable(self.database)?;
        self.to.empty(self.database, self.files, &self.mark)?;
        if self.from.has_no_store(self.files) {
            return Ok(Copied::default());
        }
        let mut session = self.session()?;
        let (store, operations) = self
            .from
            .attach(session.as_mut(), self.files, ("from", true))?;
        let mut count = |part: &Part, table: &str| -> Result<i64, MoveError> {
            if !part.tables(session.as_mut())?.contains(&table.to_owned()) {
                return Ok(0);
            }
            let of = part.table(table);
            query::number(session.as_mut(), &sql!("SELECT count(*) FROM {of}", of))
        };
        let mut copied = Copied {
            tables: count(&store, "ducklake_table")?,
            versions: count(&store, "ducklake_snapshot")?,
            files: count(&store, "ducklake_data_file")?,
            operations: 0,
        };
        if let Some(operations) = &operations {
            for table in TABLES_OF {
                copied.operations += count(operations, table)?;
            }
        }
        Ok(copied)
    }

    /// Copies both, reads them back whole and compares them (MG-REQ-0535.2). The new side is
    /// then ready to be named in `project.toml`; until it is, the former one is in use, and the
    /// same move begins again.
    ///
    /// # Errors
    ///
    /// Fails when a step does, and with [`MoveError::Differs`] when the copy is not the same.
    pub fn copy(&self) -> Result<(), MoveError> {
        if self.from.has_no_store(self.files) {
            // A project that never loaded: its history alone is copied, with an empty store.
            self.make(&self.from)?;
        }
        self.write_kept_rows()?;
        self.to.empty(self.database, self.files, &self.mark)?;
        let copying = self.to.begin(self.database, self.files, &self.mark)?;
        self.make(&copying)?;
        let mut session = self.session()?;
        let from = self
            .from
            .attach(session.as_mut(), self.files, ("from", true))?;
        let to = copying.attach(session.as_mut(), self.files, ("new", false))?;
        copy_part(session.as_mut(), (&from.0, &to.0), true)?;
        if let (Some(from), Some(to)) = (&from.1, &to.1) {
            copy_part(session.as_mut(), (from, to), false)?;
        }
        drop(session);
        self.compare(&copying)?;
        copying.settle(&self.to, self.files)
    }

    /// Ends a move once `project.toml` names the new side, also one that was stopped there: renames
    /// the former side, which no command reads any more (MG-REQ-0535.5), and returns
    /// where it is kept.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be renamed: it stays under its name, and is not read either.
    pub fn retire(&self) -> Result<Vec<String>, MoveError> {
        self.to.used(self.database, self.files)?;
        self.from.retire(self.database, self.files)
    }

    fn session(&self) -> Result<Box<dyn DatabaseConnection>, MoveError> {
        self.database
            .connect(&DatabaseLocation::InMemory)
            .map_err(failed(text!("upkeep-move-to-connect")))
    }

    /// Writes the rows that DuckLake keeps in the catalog to data files: the two kinds keep them
    /// in different types (MG-REQ-0535.4).
    fn write_kept_rows(&self) -> Result<(), MoveError> {
        let doing = || text!("upkeep-move-to-flush");
        let mut session = self.session()?;
        let store = &self.from.store;
        session
            .attach_ducklake(&store.catalog, &DuckLakeAccess::default())
            .map_err(|error| self.from.hidden(error))
            .map_err(failed(doing()))?;
        session
            .execute(
                &sql!("CALL ducklake_flush_inlined_data(?)"),
                &[SqlValue::Text(store.catalog.alias.clone())],
            )
            .map(|_| ())
            .map_err(failed(doing()))
    }

    /// Makes the empty tables of `side`, as a new project does.
    fn make(&self, side: &Side) -> Result<(), MoveError> {
        let mut session = self.session()?;
        session
            .attach_ducklake(&side.store.catalog, &DuckLakeAccess::default())
            .map_err(|error| side.hidden(error))
            .map_err(failed(text!("upkeep-move-to-make")))?;
        OpsStore::open(self.database, self.files, &side.operations, self.clock)
            .map(|_| ())
            .map_err(|error| {
                failed(text!("upkeep-move-to-make"))(PortError::Failed(message!(
                    "upkeep-of-operations",
                    error = error.to_string()
                )))
            })
    }

    /// Compares what `side` holds with what is copied (MG-REQ-0535.2).
    fn compare(&self, side: &Side) -> Result<(), MoveError> {
        let mut session = self.session()?;
        let from = self
            .from
            .attach(session.as_mut(), self.files, ("from", true))?;
        let to = side.attach(session.as_mut(), self.files, ("new", true))?;
        compare::parts(session.as_mut(), (&from.0, &to.0))?;
        if let (Some(from), Some(to)) = (&from.1, &to.1) {
            compare::parts(session.as_mut(), (from, to))?;
        }
        drop(session);
        compare::stores(self.database, (&self.from, side))
    }
}

/// Copies every row of the tables of `from` to those of `to`, in one transaction. With `whole`, a
/// table that `to` lacks is made too: DuckLake makes some only when it needs them.
fn copy_part(
    session: &mut dyn DatabaseConnection,
    (from, to): (&Part, &Part),
    whole: bool,
) -> Result<(), MoveError> {
    let there = to.tables(session)?;
    let tables = from.tables(session)?;
    let mut run = |statement: mergus_ports::SqlText, table: &str| {
        session
            .execute(&statement, &[])
            .map(|_| ())
            .map_err(failed(text!("upkeep-move-to-copy", table)))
    };
    run(sql!("BEGIN"), STORE)?;
    for table in &tables {
        let (old, new) = (from.table(table), to.table(table));
        if there.contains(table) {
            run(sql!("DELETE FROM {new}", new), table)?;
            run(
                sql!("INSERT INTO {new} BY NAME SELECT * FROM {old}", new, old),
                table,
            )?;
        } else if whole {
            run(
                sql!("CREATE TABLE {new} AS SELECT * FROM {old}", new, old),
                table,
            )?;
        }
    }
    run(sql!("COMMIT"), STORE)
}

/// The size in bytes of what a former side of `project` kept beside its catalog and its operations,
/// with where it is (MG-REQ-0535.5).
fn former_files(files: &dyn FileSystem, folders: &[&Path]) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    for folder in folders {
        for path in files.list_dir(folder).unwrap_or_default() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.contains(".before-") && name.ends_with(".sqlite") {
                let size = files.entry(&path).map_or(0, |entry| entry.size);
                found.push((path, size));
            }
        }
    }
    found.sort();
    found
}

/// Holds what writes in the project of the work folder `work` while its catalog moves; `None` when
/// another command moves it.
///
/// # Errors
///
/// Fails when the lock cannot be taken.
pub fn hold_writers(files: &dyn FileSystem, work: &Path) -> Result<Option<FileLock>, MoveError> {
    let doing = || text!("upkeep-move-to-lock");
    files.create_dir_all(work).map_err(failed(doing()))?;
    files.lock(&work.join(LOCK)).map_err(failed(doing()))
}

/// Waits while the catalog of the project of the work folder `work` moves (MG-REQ-0535.1). Returns
/// whether it ended.
fn wait_for_move(files: &dyn FileSystem, clock: &dyn Clock, work: &Path) -> bool {
    let lock = work.join(LOCK);
    for _ in 0..WAITS {
        // `None` is a lock that another command holds; without its file nothing moves.
        if !matches!(files.lock_existing(&lock), Ok(None)) {
            return true;
        }
        clock.sleep(PAUSE);
    }
    false
}

impl Side {
    /// The side of `store` and `operations`.
    #[must_use]
    pub fn new(store: SqlCatalog, operations: OpsSettings) -> Self {
        Self { store, operations }
    }
}

/// `name`, quoted, for a statement that PostgreSQL runs itself.
fn schema(name: &str) -> mergus_ports::SqlText {
    quote_identifier(name)
}
