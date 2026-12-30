//! Operations for a project on simulated files (MG-REQ-0536): the engine that a test gives keeps
//! them in a file that is really there, or in memory, whatever place the project names.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arrow::record_batch::RecordBatch;
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Extension, FileSystem, LoadedExtension, MacroRun, PortError, Resources, ResultColumn,
    SessionLimit, SessionLock, SqlText, SqlValue,
};

use crate::rng::lock;

/// How a statement that attaches operations begins; its first parameter is their place.
const ATTACH: &str = "ATTACH ?";
/// What makes it write nothing.
const READ_ONLY: &str = "READ_ONLY";
/// A SQLite database in memory: each session that attaches it finds it empty.
const IN_MEMORY: &str = ":memory:";

/// The engine of operations, which keeps those of every place in one file.
pub struct SimOperations {
    database: Box<dyn Database>,
    file: Option<PathBuf>,
}

impl SimOperations {
    /// Operations in the SQLite `file` of `database`.
    #[must_use]
    pub fn in_file(database: Box<dyn Database>, file: &Path) -> Self {
        Self {
            database,
            file: Some(file.to_path_buf()),
        }
    }

    /// Operations that `database` forgets when the command that wrote them ends its session.
    #[must_use]
    pub fn in_memory(database: Box<dyn Database>) -> Self {
        let file = None;
        Self { database, file }
    }

    /// The file; `None` in memory.
    #[must_use]
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// `inner`, which attaches these operations whatever place it is given.
    fn attaching(&self, inner: Box<dyn DatabaseConnection>) -> Box<dyn DatabaseConnection> {
        let file = self.file.as_ref().map(|file| file.display().to_string());
        let place = file.unwrap_or_else(|| IN_MEMORY.to_owned());
        let moved = Moved::To(place);
        Box::new(Attaching { inner, moved })
    }
}

impl Database for SimOperations {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(self.attaching(self.database.connect(location)?))
    }

    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(self.attaching(self.database.connect_own()?))
    }
}

/// The engine of a command that runs on simulated files: a file of operations or of a store that it
/// makes is there for the next look, as SQLite would leave it.
pub struct SeenDatabase<'a> {
    database: &'a dyn Database,
    files: &'a dyn FileSystem,
    made: Arc<Mutex<Vec<PathBuf>>>,
}

impl<'a> SeenDatabase<'a> {
    /// What `database` makes, seen in `files`.
    #[must_use]
    pub fn new(database: &'a dyn Database, files: &'a dyn FileSystem) -> Self {
        let made = Arc::default();
        Self {
            database,
            files,
            made,
        }
    }

    /// `database`, a form of its own database, whose files are seen too.
    fn telling(&self, database: Box<dyn Database>) -> Option<Box<dyn Database>> {
        let made = Arc::clone(&self.made);
        Some(Box::new(Telling { database, made }))
    }

    /// Leaves the files that were made in the simulated file system. One that cannot be written
    /// is not seen.
    fn leave(&self) {
        for path in lock(&self.made).drain(..) {
            if !self.files.exists(&path).unwrap_or(true) {
                let folder = path.parent().unwrap_or(&path);
                let _ = self.files.create_dir_all(folder);
                let _ = self.files.write(&path, b"");
            }
        }
    }
}

impl Drop for SeenDatabase<'_> {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Database for SeenDatabase<'_> {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.leave();
        Ok(told(self.database.connect(location)?, &self.made))
    }

    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.leave();
        Ok(told(self.database.connect_own()?, &self.made))
    }

    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.database.connect_files(location)
    }

    fn spilling_to(&self, dir: &Path) -> Option<Box<dyn Database>> {
        self.telling(self.database.spilling_to(dir)?)
    }

    fn resources(&self) -> Result<Option<Resources>, PortError> {
        self.database.resources()
    }

    fn limited_to(&self, limit: SessionLimit) -> Option<Box<dyn Database>> {
        self.telling(self.database.limited_to(limit)?)
    }

    fn session_limit(&self) -> Option<SessionLimit> {
        self.database.session_limit()
    }

    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        self.database.run_macros(script)
    }
}

/// A database that [`SeenDatabase`] gave with a limit or a folder of its own.
struct Telling {
    database: Box<dyn Database>,
    made: Arc<Mutex<Vec<PathBuf>>>,
}

impl Telling {
    fn over(&self, database: Box<dyn Database>) -> Box<dyn Database> {
        let made = Arc::clone(&self.made);
        Box::new(Self { database, made })
    }
}

impl Database for Telling {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(told(self.database.connect(location)?, &self.made))
    }

    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(told(self.database.connect_own()?, &self.made))
    }

    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.database.connect_files(location)
    }

    fn spilling_to(&self, dir: &Path) -> Option<Box<dyn Database>> {
        self.database.spilling_to(dir).map(|it| self.over(it))
    }

    fn resources(&self) -> Result<Option<Resources>, PortError> {
        self.database.resources()
    }

    fn limited_to(&self, limit: SessionLimit) -> Option<Box<dyn Database>> {
        self.database.limited_to(limit).map(|it| self.over(it))
    }

    fn session_limit(&self) -> Option<SessionLimit> {
        self.database.session_limit()
    }

    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        self.database.run_macros(script)
    }
}

/// `inner`, which adds to `made` the files it makes.
fn told(
    inner: Box<dyn DatabaseConnection>,
    made: &Arc<Mutex<Vec<PathBuf>>>,
) -> Box<dyn DatabaseConnection> {
    let moved = Moved::Told(Arc::clone(made));
    Box::new(Attaching { inner, moved })
}

/// What a connection does with the place of the operations it attaches.
#[derive(Clone)]
enum Moved {
    /// It attaches this file instead.
    To(String),
    /// It tells the place of those it can write.
    Told(Arc<Mutex<Vec<PathBuf>>>),
}

/// A connection that attaches operations as `moved` says.
struct Attaching {
    inner: Box<dyn DatabaseConnection>,
    moved: Moved,
}

impl DatabaseConnection for Attaching {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.inner.interrupt_on(cancel);
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.inner.lock(lock)
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        let attached = match params {
            [SqlValue::Text(place)] if sql.as_str().starts_with(ATTACH) => place,
            _ => return self.inner.execute(sql, params),
        };
        match &self.moved {
            Moved::To(file) => self.inner.execute(sql, &[SqlValue::Text(file.clone())]),
            Moved::Told(made) => {
                let done = self.inner.execute(sql, params)?;
                if !sql.as_str().contains(READ_ONLY) {
                    lock(made).push(PathBuf::from(attached));
                }
                Ok(done)
            }
        }
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.inner.query_arrow(sql, params)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.inner.query_arrow_each(sql, params, each)
    }

    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            inner: self.inner.connect_again()?,
            moved: self.moved.clone(),
        }))
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.inner.describe(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog, access)?;
        if let (Moved::Told(made), Some(file), false) =
            (&self.moved, catalog.sqlite(), access.read_only)
        {
            lock(made).push(PathBuf::from(file));
        }
        Ok(())
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}
